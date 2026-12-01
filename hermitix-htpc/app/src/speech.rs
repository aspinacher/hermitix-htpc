//! speech（M7-e）：朗读=当前页高亮跟读的 app 层后端实现（BOO-14，播放非生成）。
//! 页面 book.tts｜功能点 BOO-14（Should：TTS）｜契约锚点：05 §368「T 键开启,
//! 当前页高亮跟读（播放非生成），媒体键映射上一段/下一段」+ 01 §460「BOO-14 的
//! TTS 是播放不是生成……BOO-23（Edge TTS 外联 / 离线 Piper 60MB+）判定位外,
//! 不产出音频文件」。
//!
//! 【施工展开口径】
//! - **端口归属**：hermitix-book `tts.rs` 持 `SpeechOutput` 端口 trait（播/停/查
//!   三动作）与跟读状态机，crate 内零音频/TTS 依赖；本模块=app 层 Windows 真后端
//!   （分层裁决：Win32 平台实现归 app，book 域端口保持平台无关）。
//! - **播放非生成（BOO-14 红线）**：只经系统 SAPI（SpVoice）朗读——本地内置、
//!   离线零外联；不合成音频、不落盘任何音频文件、不引入 TTS 引擎依赖
//!   （libmpv/tts 引擎同理禁；Edge TTS 外联=BOO-23 定位外）。
//! - **异步语义**：Speak 带 `SPF_ASYNC|SPF_PURGEBEFORESPEAK`——本方法起播即返回，
//!   完成信号以 `is_speaking` 回落 false 表达（tts.rs 跟读推进的唯一信号源；
//!   到段即播而非阻塞等待，段间隔由调用方节奏掌控）。
//! - **旋钮映射（纯函数机校）**：TtsConfig 的 rate/volume（0.5~2.0 倍率 /
//!   0.0~1.0 音量）→ SAPI `SetRate(-10..10)` / `SetVolume(0..100)`。映射为纯函数、
//!   不挂 `cfg(windows)`，非 Windows 目标同样可测（旋钮口径跨平台一致）。
//! - **非 Windows 回落**：`default_speech_output()` 在非 Windows 目标返回
//!   `SilentSpeechOutput`（不出声、不落盘、不联网）；本模块 `cfg(windows)` 部分
//!   在非 Windows 目标零编译（app 的 windows 依赖已挂 `cfg(windows)` 目标门）。
//! - **COM 线程模型**：SAPI 线程模型 MTA（`COINIT_MULTITHREADED`，进程生命周期
//!   初始化一次、不配对 CoUninitialize——与 vision M4-c 按调用配对的短生命周期
//!   `CoInitGuard` 不同，本后端为进程级长驻单例）；ISpVoice 访问全部 serialise 于
//!   `Mutex`，`unsafe impl Send/Sync` 的安全性论证见结构体定义处。

#[cfg(windows)]
use hermitix_book::tts::{normalize_config, SpeechOutput, TtsConfig};
#[cfg(windows)]
use std::sync::Mutex;
#[cfg(windows)]
use windows::Win32::Media::Speech::{
    ISpVoice, SpVoice, SPF_ASYNC, SPF_PURGEBEFORESPEAK, SPRS_IS_SPEAKING, SPVOICESTATUS,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

// ====== 旋钮映射（纯函数：TtsConfig → SAPI 值域，无平台门） ======

/// SAPI `ISpVoice::SetRate` 值域边界（Per MSDN：-10~10，0 = 正常语速）。
pub const SAPI_RATE_MIN: i32 = -10;
pub const SAPI_RATE_MAX: i32 = 10;

/// SAPI `ISpVoice::SetVolume` 值域边界（Per MSDN：0~100 百分比）。
pub const SAPI_VOLUME_MIN: u16 = 0;
pub const SAPI_VOLUME_MAX: u16 = 100;

/// 音量回落缺省：TtsConfig 缺省 0.8 × 100（非有限输入与域缺省同源）。
pub const SAPI_VOLUME_FALLBACK: u16 = 80;

/// 语速倍率（0.5~2.0）→ SAPI SetRate（-10..10）。
/// 映射 = (rate − 1.0) × 10 后四舍五入钳制；非有限（NaN/±inf）→ 0（正常语速，
/// 与 tts.rs normalize_config 非有限回落 1.0 同义——1.0 映射即 0）。纯函数。
pub fn sapi_rate(rate: f32) -> i32 {
    if !rate.is_finite() {
        return 0;
    }
    let scaled = ((rate - 1.0) * 10.0).round();
    scaled.clamp(SAPI_RATE_MIN as f32, SAPI_RATE_MAX as f32) as i32
}

/// 音量（0.0~1.0）→ SAPI SetVolume（0..100）。
/// 映射 = volume × 100 后四舍五入钳制；非有限 → 80（TtsConfig 缺省 0.8）。
/// 纯函数。
pub fn sapi_volume(volume: f32) -> u16 {
    if !volume.is_finite() {
        return SAPI_VOLUME_FALLBACK;
    }
    let scaled = (volume * 100.0).round();
    scaled.clamp(SAPI_VOLUME_MIN as f32, SAPI_VOLUME_MAX as f32) as u16
}

// ====== Windows SAPI 后端（Win32_Media_Speech；BOO-14 app 层真实现） ======

/// SAPI 语音后端（进程级长驻单例；app 启动期构造后贯穿 GTK 生命周期）。
///
/// # Send/Sync 安全性论证（unsafe impl）
/// ISpVoice 经 windows-rs `define_interface!` 生成，不自动实现 Send/Sync（COM
/// 接口指针）。本包装的安全性依据：
/// 1. **线程模型一致**：构造时 `CoInitializeEx(COINIT_MULTITHREADED)` 置 MTA，
///    SAPI in-proc 对象按 MTA 语义跨线程调用（无单元亲缘性）；
/// 2. **访问全串行**：所有 ISpVoice 方法调用都在同一把 `Mutex` 保护区内完成，
///    守卫生命周期覆盖整个 vtable 调用（不存在跨线程并发/重入访问）；
/// 3. **无指针逃逸**：ISpVoice 引用不逃出 Mutex 守卫作用域（方法签名为 `&self`
///    消费式，不返回内部指针；GetStatus 输出写入调用方栈上结构）。
///
/// 若未来在 app 层引入 STA 组件（CoInitializeEx 置 STA 的库），须重新评审本 impl。
#[cfg(windows)]
pub struct SapiSpeechOutput {
    /// 已创建的 SpVoice（None = 构造期 CoCreateInstance 失败，出声时以 Err 报出）。
    voice: Mutex<Option<ISpVoice>>,
}

// SAFETY: 论证见 `SapiSpeechOutput` 文档注释（MTA + Mutex 全串行 + 无指针逃逸）。
#[cfg(windows)]
unsafe impl Send for SapiSpeechOutput {}
#[cfg(windows)]
unsafe impl Sync for SapiSpeechOutput {}

#[cfg(windows)]
impl SapiSpeechOutput {
    /// 构造后端：MTA 初始化（进程生命周期一次）+ CoCreateInstance SpVoice。
    /// CoCreateInstance 失败不 panic——落 None，出声调用时经 `speak` 返回 Err
    /// （跟读面板提示不可用；静默降级由调用方决定）。
    pub fn new() -> Self {
        // 进程生命周期初始化一次；返回值显式丢弃——S_FALSE（已初始化）与
        // RPC_E_CHANGED_MODE（宿主已置 STA）均非致命，后端继续工作仅降级到
        // 宿主 apartment 语义；真失败（E_OUTOFMEMORY 等）会在下方
        // CoCreateInstance 处以 Err 浮出，不双报。
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // punkouter=None（无聚合）：P0 = Option<&IUnknown>（Param 的 Option<&T>  blanket impl）。
        let created = unsafe {
            CoCreateInstance::<Option<&windows::core::IUnknown>, ISpVoice>(
                &SpVoice, None, CLSCTX_ALL,
            )
        };
        match created {
            Ok(voice) => Self {
                voice: Mutex::new(Some(voice)),
            },
            Err(error) => {
                eprintln!("SAPI SpVoice 创建失败（朗读不可用）：{error}");
                Self {
                    voice: Mutex::new(None),
                }
            }
        }
    }

    /// 锁防护区（毒化恢复：持锁线程 panic 时不级联中毒，取内层守卫继续）。
    fn guard(&self) -> std::sync::MutexGuard<'_, Option<ISpVoice>> {
        self.voice
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(windows)]
impl SpeechOutput for SapiSpeechOutput {
    fn speak(&self, text: &str, config: &TtsConfig) -> Result<(), String> {
        // 空/纯空白段不进 SAPI（段表已由 split_segments 保证有内容，此处兜底防
        // 空文本触发 SAPI 错误码）。
        if text.trim().is_empty() {
            return Ok(());
        }
        // 复用域钳制（NaN/非有限回落缺省、越界归位）——与 tts.rs 跟读态同源。
        let config = normalize_config(config.clone());
        let mut guard = self.guard();
        let Some(voice) = guard.as_mut() else {
            return Err("SAPI 后端不可用（SpVoice 未创建）".to_string());
        };
        // 旋钮先置位再起播（段间配置可运行时调整，幂等重放）。
        unsafe {
            voice
                .SetRate(sapi_rate(config.rate))
                .map_err(|error| format!("SAPI SetRate 失败：{error}"))?;
            voice
                .SetVolume(sapi_volume(config.volume))
                .map_err(|error| format!("SAPI SetVolume 失败：{error}"))?;
        }
        // UTF-16 转换零拷贝损失：HSTRING::from 内部 WindowsCreateString；
        // 守卫覆盖整个 Speak vtable 调用，文本生命周期不出作用域。
        let utterance = windows::core::HSTRING::from(text);
        // SPF_ASYNC：起播即返回，完成信号以 is_speaking 回落 false 表达；
        // SPF_PURGEBEFORESPEAK：到段即播（前一段未说完也立即让位新段）。
        let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
        unsafe {
            voice
                .Speak(&utterance, flags, None)
                .map_err(|error| format!("SAPI Speak 失败：{error}"))
        }
    }

    fn stop(&self) {
        // 官方停止惯用法：空文本 + SPF_PURGEBEFORESPEAK = 清队列并停止当前发声。
        let mut guard = self.guard();
        if let Some(voice) = guard.as_mut() {
            let empty = windows::core::HSTRING::new();
            let flags = SPF_PURGEBEFORESPEAK.0 as u32;
            let _ = unsafe { voice.Speak(&empty, flags, None) };
        }
    }

    fn is_speaking(&self) -> bool {
        let mut guard = self.guard();
        let Some(voice) = guard.as_mut() else {
            return false;
        };
        // GetStatus 的 bookmark 出参本处不需要（跟读高亮以段表推进，不跟书签）。
        let mut status: SPVOICESTATUS = unsafe { core::mem::zeroed() };
        let status_ok = unsafe { voice.GetStatus(&mut status, core::ptr::null_mut()) };
        status_ok.is_ok() && status.dwRunningState == SPRS_IS_SPEAKING.0 as u32
    }
}

/// 朗读后端默认工厂（app 组装接线唯一入口；RT-4 起由阅读器组装消费）。
/// Windows → SAPI 真后端；非 Windows → 静音桩（不出声/不落盘/不联网）。
pub fn default_speech_output() -> Box<dyn hermitix_book::tts::SpeechOutput> {
    #[cfg(windows)]
    {
        Box::new(SapiSpeechOutput::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(hermitix_book::tts::SilentSpeechOutput)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ====== 旋钮映射纯函数（跨平台可测，不依赖 windows 目标门） ======

    #[test]
    fn sapi_rate_maps_multiplier_to_sapi_range() {
        assert_eq!(sapi_rate(1.0), 0, "1.0 倍率=正常语速=0");
        assert_eq!(sapi_rate(1.5), 5, "1.5→5");
        assert_eq!(sapi_rate(0.5), -5, "0.5→-5");
        assert_eq!(sapi_rate(2.0), SAPI_RATE_MAX, "上限钳 10");
        assert_eq!(sapi_rate(0.0), SAPI_RATE_MIN, "下限钳 -10");
        assert_eq!(sapi_rate(9.0), SAPI_RATE_MAX, "越界钳上限");
        assert_eq!(sapi_rate(-3.0), SAPI_RATE_MIN, "负数越界钳下限");
        assert_eq!(
            sapi_rate(f32::NAN),
            0,
            "NaN 回落正常语速（同 tts 缺省 1.0）"
        );
        // ±inf 同属非有限：统一走回落分支（与 normalize_config 非有限回落域
        // 缺省 1.0 同义，1.0 映射即 0），不与有限值共享边界钳制。
        assert_eq!(sapi_rate(f32::INFINITY), 0, "+inf 非有限回落 0");
        assert_eq!(sapi_rate(f32::NEG_INFINITY), 0, "-inf 非有限回落 0");
    }

    #[test]
    fn sapi_volume_maps_unit_to_percent() {
        assert_eq!(sapi_volume(0.8), 80, "TtsConfig 缺省 0.8→80");
        assert_eq!(sapi_volume(1.0), SAPI_VOLUME_MAX, "上限 100");
        assert_eq!(sapi_volume(0.0), SAPI_VOLUME_MIN, "下限 0");
        assert_eq!(sapi_volume(2.0), SAPI_VOLUME_MAX, "越界钳上限");
        assert_eq!(sapi_volume(-1.0), SAPI_VOLUME_MIN, "负数钳下限");
        assert_eq!(sapi_volume(0.333), 33, "四舍五入（33.3→33）");
        assert_eq!(sapi_volume(0.835), 84, "四舍五入（83.5→84）");
        assert_eq!(sapi_volume(f32::NAN), SAPI_VOLUME_FALLBACK, "NaN 回落 80");
        assert_eq!(
            sapi_volume(f32::INFINITY),
            SAPI_VOLUME_FALLBACK,
            "+inf 非有限回落 80"
        );
        assert_eq!(
            sapi_volume(f32::NEG_INFINITY),
            SAPI_VOLUME_FALLBACK,
            "-inf 非有限回落 80"
        );
    }

    // ====== 域钳制衔接（normalize_config → 映射端到端口径） ======

    #[cfg(windows)]
    #[test]
    fn sapi_mapping_after_domain_normalize() {
        use hermitix_book::tts::{normalize_config, TtsConfig};

        let over = normalize_config(TtsConfig {
            rate: 3.0,
            volume: -1.0,
        });
        assert_eq!(over.rate, 2.0, "rate 越界钳到 2.0");
        assert_eq!(sapi_rate(over.rate), SAPI_RATE_MAX, "2.0→10");
        assert_eq!(over.volume, 0.0, "volume 负数钳到 0.0");
        assert_eq!(sapi_volume(over.volume), SAPI_VOLUME_MIN, "0.0→0");

        let nan = normalize_config(TtsConfig {
            rate: f32::NAN,
            volume: f32::NAN,
        });
        assert_eq!(nan.rate, 1.0, "NaN rate 回落域缺省 1.0");
        assert_eq!(sapi_rate(nan.rate), 0, "1.0→0");
        assert_eq!(nan.volume, 0.8, "NaN volume 回落域缺省 0.8");
        assert_eq!(sapi_volume(nan.volume), SAPI_VOLUME_FALLBACK, "0.8→80");
    }

    // ====== Windows 后端行为（无发声动作，零音频副作用） ======

    #[cfg(windows)]
    #[test]
    fn sapi_backend_reports_idle_without_speaking() {
        // 构造即查询：未起播 → is_speaking 恒 false（不触发任何音频动作）。
        let backend = SapiSpeechOutput::new();
        assert!(!backend.is_speaking(), "新构造后端不应处于发声态");
    }

    #[cfg(windows)]
    #[test]
    fn sapi_backend_stop_is_idempotent() {
        // 空转停止不 panic 不报错（幂等；真实停止路径由 RT-4 跟读面板消费）。
        let backend = SapiSpeechOutput::new();
        backend.stop();
        backend.stop();
    }

    #[cfg(windows)]
    #[test]
    fn sapi_backend_skips_empty_text() {
        // 空段不进 SAPI（Ok 短路，不出声）。
        let backend = SapiSpeechOutput::new();
        let config = hermitix_book::tts::TtsConfig::default();
        assert!(backend.speak("", &config).is_ok(), "空文本短路 Ok");
        assert!(backend.speak("   \n\t ", &config).is_ok(), "纯空白短路 Ok");
    }
}
