//! heic（M4-c 预置平移旧 heic_preview.rs 143 行 + upload 侧接线归 vision-upload-worker）：
//! HEIC/HEIF → JPEG 客户端转码（VIS-15 客户端半）。
//!
//! 仅 Windows：走 WIC（Windows Imaging Component）调用系统 HEIF 图像扩展解码
//! HEIC/HEIF 字节，重编码为 JPEG，供 upload 上传后登记 thumb-source 端点
//! （服务端以 FFD8 头校验 raw JPEG）。
//! 三级回退（legacy VIS-15 详设）：服务端 convert → 本地 WIC → 提示；本模块=第二级，
//! 任何一步失败一律返回 None（优雅降级：调用方按原流程仅上传原图，不 panic）。
//! windows crate 以 target='cfg(windows)' 门引入（07 §7 三步走白名单 29→30 项）。

/// 统一失败哨兵（E_FAIL）：仅用于"流程走到这里即视为转码失败"的分支
#[cfg(windows)]
fn e_preview_failed() -> windows::core::Error {
    windows::core::Error::from_hresult(windows::core::HRESULT(0x8000_4005_u32 as i32))
}

/// COM 初始化平衡：CoInitializeEx 成功时配对 CoUninitialize（含早退路径）
#[cfg(windows)]
struct CoInitGuard(bool);

#[cfg(windows)]
impl Drop for CoInitGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// HEIC/HEIF 字节 → JPEG 预览字节；非 Windows 目标或任何失败一律 None。
/// 容器自检（ISO BMFF：`ftyp` 必在 4..8）跨平台先行，省去非 HEIC 输入的 COM 初始化。
pub fn try_make_jpeg_preview(heic_bytes: &[u8]) -> Option<Vec<u8>> {
    if heic_bytes.len() < 12 || &heic_bytes[4..8] != b"ftyp" {
        return None;
    }
    #[cfg(windows)]
    {
        match wic_heic_to_jpeg(heic_bytes) {
            // 回读结果先自检 FFD8 头再返回（服务端同款校验，防把非法字节当战果）
            Ok(jpeg) if jpeg.starts_with(&[0xFF, 0xD8]) => Some(jpeg),
            Ok(_) => None,
            Err(_) => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = heic_bytes;
        None
    }
}

#[cfg(windows)]
fn wic_heic_to_jpeg(heic_bytes: &[u8]) -> windows::core::Result<Vec<u8>> {
    use windows::Win32::Foundation::{HGLOBAL, RPC_E_CHANGED_MODE};
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat32bppBGRA,
        IWICBitmapFrameEncode, IWICBitmapSource, IWICImagingFactory, IWICStream,
        WICBitmapEncoderNoCache, WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, IPropertyBag2};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IStream, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        STREAM_SEEK_SET,
    };

    unsafe {
        // 上传工作线程无 COM 环境，自行初始化 MTA；RPC_E_CHANGED_MODE 表示线程已按
        // 其他 apartment 模式初始化过，仍可继续使用 COM，但不补配对 CoUninitialize
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Err(windows::core::Error::from(hr));
        }
        let _com = CoInitGuard(hr.is_ok());

        // 内存字节 → WIC 流 → HEIC 解码器（依赖系统 HEIF 图像扩展）
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let in_stream: IWICStream = factory.CreateStream()?;
        in_stream.InitializeFromMemory(heic_bytes)?;
        let decoder = factory.CreateDecoderFromStream(
            &in_stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let decoded = decoder.GetFrame(0)?;

        // 解码源统一转换到 32bppBGRA（WIC 内部级联转换；格式已兼容时零拷贝返回原源）
        let source: IWICBitmapSource =
            WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &decoded)?;
        let mut width = 0u32;
        let mut height = 0u32;
        source.GetSize(&mut width, &mut height)?;
        // 0 尺寸或超过 1 亿像素视为异常输入（防 OOM panic）
        if width == 0 || height == 0 || width as u64 * height as u64 > 100_000_000 {
            return Err(e_preview_failed());
        }
        let stride = width.checked_mul(4).ok_or_else(e_preview_failed)?;
        let buf_len = stride.checked_mul(height).ok_or_else(e_preview_failed)?;
        let mut pixels = vec![0u8; buf_len as usize];
        source.CopyPixels(std::ptr::null(), stride, &mut pixels)?;

        // HGLOBAL 内存流 + JPEG 编码器（质量走编码器默认值）
        let out_stream: IStream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&out_stream, WICBitmapEncoderNoCache)?;

        let mut frame_encode: Option<IWICBitmapFrameEncode> = None;
        let mut frame_props: Option<IPropertyBag2> = None;
        encoder.CreateNewFrame(&mut frame_encode, &mut frame_props)?;
        let frame_enc = frame_encode.ok_or_else(e_preview_failed)?;
        let frame_bag = frame_props.ok_or_else(e_preview_failed)?;
        frame_enc.Initialize(&frame_bag)?;

        // 与编码器协商像素格式：JPEG 编码器原生接受 32bppBGRA 输入；
        // 若被改写为其他格式则字节布局不再匹配，放弃转码（返回 None）
        let mut negotiated = GUID_WICPixelFormat32bppBGRA;
        frame_enc.SetPixelFormat(&mut negotiated)?;
        if negotiated != GUID_WICPixelFormat32bppBGRA {
            return Err(e_preview_failed());
        }
        frame_enc.SetSize(width, height)?;
        frame_enc.WritePixels(height, stride, &pixels)?;
        frame_enc.Commit()?;
        encoder.Commit()?;

        // 回读编码结果（JPEG 字节）
        out_stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut jpeg = Vec::with_capacity(64 * 1024);
        let mut chunk = [0u8; 64 * 1024];
        loop {
            let mut got: u32 = 0;
            // ISequentialStream::Read 返回 HRESULT（S_FALSE=读满前提前结束，均视为正常）
            let hr_read = out_stream.Read(
                chunk.as_mut_ptr() as *mut core::ffi::c_void,
                chunk.len() as u32,
                Some(&mut got),
            );
            if hr_read.is_err() {
                return Err(windows::core::Error::from(hr_read));
            }
            if got == 0 {
                break;
            }
            jpeg.extend_from_slice(&chunk[..got as usize]);
            if (got as usize) < chunk.len() {
                break;
            }
        }
        Ok(jpeg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 容器自检：短输入（<12 字节）直接 None，不触 COM。
    #[test]
    fn rejects_too_short_input() {
        assert!(try_make_jpeg_preview(&[]).is_none());
        assert!(try_make_jpeg_preview(b"ftyp").is_none());
        assert!(try_make_jpeg_preview(&[0u8; 11]).is_none());
    }

    /// 容器自检：非 ISO BMFF 容器（4..8 非 `ftyp`）直接 None。
    #[test]
    fn rejects_non_ftyp_container() {
        let mut not_heic = vec![0u8; 32];
        not_heic[4..8].copy_from_slice(b"jp2 ");
        assert!(try_make_jpeg_preview(&not_heic).is_none());
    }

    /// ftyp 容器通过自检的行为按目标分流：Windows 走 WIC（此处无系统 HEIF 扩展的
    /// 合成字节预期 Some/None 由实际解码决定，不断言战果只断言不 panic）；
    /// 非 Windows 恒 None（优雅降级）。合法 ftyp 头 + 垃圾体不得 panic。
    #[test]
    fn ftyp_container_never_panics() {
        let mut fake_heic = vec![0u8; 64];
        fake_heic[4..8].copy_from_slice(b"ftyp");
        let _ = try_make_jpeg_preview(&fake_heic);
    }

    /// 容器自检：JPEG 头（FFD8…JFIF）4..8 非 `ftyp` → None（跨平台可测，不触 COM）。
    #[test]
    fn rejects_jpeg_header_container() {
        let mut jpeg = vec![0u8; 32];
        jpeg[0] = 0xFF;
        jpeg[1] = 0xD8;
        jpeg[4..8].copy_from_slice(b"JFIF");
        assert!(try_make_jpeg_preview(&jpeg).is_none());
    }

    /// 容器自检：ftyp 在但品牌非 heic/heif（如 `ftypmp42`）→ 跨平台 None
    /// （Windows 侧 WIC 亦无法为 mp42 容器找到解码器；不进本域转码 happy path）。
    #[test]
    fn rejects_non_heic_brand_container() {
        let mut ftyp_mp42 = vec![0u8; 32];
        ftyp_mp42[4..8].copy_from_slice(b"ftyp");
        ftyp_mp42[8..12].copy_from_slice(b"mp42");
        assert!(try_make_jpeg_preview(&ftyp_mp42).is_none());
    }
}
