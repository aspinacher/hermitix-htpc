use thiserror::Error;

pub type HermitResult<T> = Result<T, HermitError>;

/// 全局错误类型：客户端与服务端共享同一语义，HTTP 映射见 status_code。
#[derive(Debug, Error)]
pub enum HermitError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("unauthorized")]
    Unauthorized,
    #[error("forbidden")]
    Forbidden,
    #[error("rate limited (retry after {retry_after_secs:?}s)")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("external service `{service}` failed: {message}")]
    External { service: String, message: String },
    #[error("internal error: {0}")]
    Internal(String),
}

impl HermitError {
    /// HTTP 状态码映射，服务端与客户端错误展示统一使用。
    pub fn status_code(&self) -> u16 {
        match self {
            HermitError::NotFound(_) => 404,
            HermitError::Conflict(_) => 409,
            HermitError::Validation(_) => 422,
            HermitError::Unauthorized => 401,
            HermitError::Forbidden => 403,
            HermitError::RateLimited { .. } => 429,
            HermitError::External { .. } => 502,
            HermitError::Internal(_) => 500,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping_is_stable() {
        assert_eq!(
            HermitError::NotFound(String::from("game")).status_code(),
            404
        );
        assert_eq!(HermitError::Unauthorized.status_code(), 401);
        assert_eq!(
            HermitError::RateLimited {
                retry_after_secs: Some(30)
            }
            .status_code(),
            429
        );
        assert_eq!(
            HermitError::External {
                service: String::from("steam"),
                message: String::from("x")
            }
            .status_code(),
            502
        );
    }
}
