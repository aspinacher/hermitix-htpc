//! upload（M4-c，vision-upload-worker 施工）：上传队列=进度/暂停/失败重试/断点续传。
//! 详见子模块头注释（rule-22 split）。

pub mod engine;
pub mod types;

pub use engine::{
    is_heic_format, run_upload, RecoveryReport, RunnerControl, ThumbSourceOutcome, UploadOutcome,
    UploadProgress, UploadSession,
};
pub use types::{
    LocalReject, PhotoDto, UploadStatus, UploadTask, MAX_RETRY_AFTER_SECS, MAX_UPLOAD_ATTEMPTS,
    MAX_UPLOAD_BYTES, RECOVER_SCAN_LIMIT, RETRY_BASE_MS, RETRY_MAX_MS, UPLOAD_EXT_WHITELIST,
};

#[path = "upload/tests.rs"]
#[cfg(test)]
mod tests;
