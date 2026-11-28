//! 包下载引擎（T-E7-05）：进度回调、取消、sha256 校验。
//! M2 拍平（B1 核心改造点）：传输一律经 `crate::client::AuthAdapter::stream_get`
//! → hermitix-net `ApiClient::request_stream`（net 执行器统一限流/超时/流式预算），
//! 删旧 reqwest::blocking 自建 client 反模式；reqwest Response 类型不出 client 模块
//! （B1：域不命名 reqwest 类型），逐 chunk 回调驱动 bytes 累加 + 增量 sha256 + 取消语义不变。
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct DownloadResult {
    pub bytes: Vec<u8>,
    pub sha256_valid: bool,
    pub cancelled: bool,
}

/// 下载文件并校验 SHA-256。cancel 置位立即停止。
pub async fn download_and_verify(
    client: &crate::client::AuthAdapter,
    url: &str,
    expected_sha256: &str,
    cancel: &Arc<AtomicBool>,
    progress: impl Fn(u64, u64),
) -> Result<DownloadResult, String> {
    download_and_verify_auth(client, url, expected_sha256, cancel, progress, None).await
}

/// 带 Bearer 头的下载（包目录制品下载需登录；T-E7-04/06）。
/// bearer 经 `RequestOpts::auth(AuthMode::Bearer)` 传递（AuthAdapter 已封装 TokenStore 注入）。
pub async fn download_and_verify_auth(
    client: &crate::client::AuthAdapter,
    url: &str,
    expected_sha256: &str,
    cancel: &Arc<AtomicBool>,
    progress: impl Fn(u64, u64),
    bearer: Option<&str>,
) -> Result<DownloadResult, String> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(DownloadResult {
            bytes: Vec::new(),
            sha256_valid: false,
            cancelled: true,
        });
    }

    // 流式 GET 经 AuthAdapter::stream_get 直通（内部 net ApiClient::request_stream：
    // stream=true 禁 total 超时、Background 限流队列、bearer 经 seat_token+AuthMode::Bearer
    // 注入——「有 bearer 才带头」语义保留；reqwest Response 类型留在 client 内，B1 纯净）。
    // on_chunk(done, total, chunk) 逐块：bytes 累加 + 增量喂 Sha256 + progress 回调；
    // cancel 置位即回调返回 Err 中止读流（旧立即停语义）。
    let mut bytes: Vec<u8> = Vec::new();
    let mut hasher = sha2::Sha256::new();
    let stream_res = client
        .stream_get(url, bearer, |done: u64, total: u64, chunk: &[u8]| {
            if cancel.load(Ordering::Relaxed) {
                return Err(crate::core::HermitError::Validation(String::from(
                    "cancelled",
                )));
            }
            bytes.extend_from_slice(chunk);
            hasher.update(chunk);
            progress(done, total);
            Ok(())
        })
        .await;
    if cancel.load(Ordering::Relaxed) {
        return Ok(DownloadResult {
            bytes: Vec::new(),
            sha256_valid: false,
            cancelled: true,
        });
    }
    stream_res.map_err(|e| format!("download: {e}"))?;

    // SHA-256 校验（增量摘要汇总 vs 期望值）
    use sha2::Digest;
    let hash: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let valid = hash.eq_ignore_ascii_case(expected_sha256);

    Ok(DownloadResult {
        bytes,
        sha256_valid: valid,
        cancelled: false,
    })
}

/// SHA-256（sha2 crate；T-E7-01 完整性校验真实现，替换 FNV 占位）。
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data);
    let d = h.finalize();
    d.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        // FIPS 180-4 已知向量
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }
}
