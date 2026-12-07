//! 图片域时间线桥（2026-12-05 图片域 UI 首批：VIS-01/02/VIS-11 只读）。
//! 详见子模块头注释（rule-22 split）。

mod bridge;
mod browse;
mod dispatch;
mod pages;
mod shared;

pub use bridge::context;

#[allow(unused_imports)]
use shared::*;
