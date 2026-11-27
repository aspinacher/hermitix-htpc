//! 包下载引擎（T-E7-05）：进度回调、取消、sha256 校验。
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct DownloadResult {
    pub bytes: Vec<u8>,
    pub sha256_valid: bool,
    pub cancelled: bool,
}

/// 下载文件并校验 SHA-256。cancel 置位立即停止。
pub fn download_and_verify(
    url: &str,
    expected_sha256: &str,
    cancel: &Arc<AtomicBool>,
    progress: impl Fn(u64, u64),
) -> Result<DownloadResult, String> {
    download_and_verify_auth(url, expected_sha256, cancel, progress, None)
}

/// 带 Bearer 头的下载（包目录制品下载需登录；T-E7-04/06）。
pub fn download_and_verify_auth(
    url: &str,
    expected_sha256: &str,
    cancel: &Arc<AtomicBool>,
    progress: impl Fn(u64, u64),
    bearer: Option<&str>,
) -> Result<DownloadResult, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|e| format!("client: {e}"))?;

    if cancel.load(Ordering::Relaxed) {
        return Ok(DownloadResult { bytes: Vec::new(), sha256_valid: false, cancelled: true });
    }

    let mut req = client.get(url);
    if let Some(t) = bearer {
        req = req.bearer_auth(t);
    }
    let resp = req
        .send()
        .map_err(|e| format!("download: {e}"))?;
    let total = resp.content_length().unwrap_or(0);

    let mut bytes: Vec<u8> = Vec::with_capacity(total as usize);
    for chunk in resp.bytes().map_err(|e| format!("body: {e}"))?.chunks(64 * 1024) {
        if cancel.load(Ordering::Relaxed) {
            return Ok(DownloadResult { bytes: Vec::new(), sha256_valid: false, cancelled: true });
        }
        bytes.extend_from_slice(chunk);
        progress(bytes.len() as u64, total);
    }

    // SHA-256 校验
    let hash = sha256_hex(&bytes);
    let valid = hash.eq_ignore_ascii_case(expected_sha256);

    Ok(DownloadResult { bytes, sha256_valid: valid, cancelled: false })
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