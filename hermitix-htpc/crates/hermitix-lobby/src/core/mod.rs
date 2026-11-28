//! hermitix-lobby 领域核心（ADR-001）：DTO、错误与共享类型，不依赖任何 UI 框架。
pub mod catalog;
pub mod dto;
pub mod error;
pub mod redact;

pub use error::{HermitError, HermitResult};
