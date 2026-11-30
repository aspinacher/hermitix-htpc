//! 错误处理：UiError 与对话框助手。
//!
//! 约定（05 §5.3 空态/错误态规范精神）：壳层错误分级两路——
//! ① 启动期致命错误（adw 初始化失败等）→ `UiError` 上抛 `run()` 落 stderr；
//! ② 页面期可恢复错误（网络/数据）→ `show_error_dialog` 模态呈现，不中断壳层。

use std::fmt;

use gtk4::Window;

/// 壳层启动期错误（本期仅初始化链路；域错误随 UiMsg 通道批次另立枚举）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiError {
    /// adw/gtk 运行时初始化失败（无显示环境或库损坏）。
    InitFailed(String),
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UiError::InitFailed(cause) => write!(f, "初始化失败：{cause}"),
        }
    }
}

impl std::error::Error for UiError {}

/// 模态错误对话框（页面期可恢复错误统一入口；标题=来源模块，消息=可读原因）。
pub fn show_error_dialog(parent: &Window, source: &str, message: &str) {
    // GTK 4.10+ 推荐 AlertDialog（MessageDialog 自 4.10 起 deprecated；v4_12 特性已启用）。
    let dialog = gtk4::AlertDialog::builder()
        .message(message)
        .detail(source)
        .build();
    dialog.choose(Some(parent), gtk4::gio::Cancellable::NONE, |_| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_error_display_is_readable_chinese() {
        let err = UiError::InitFailed("no display".into());
        assert_eq!(err.to_string(), "初始化失败：no display");
    }
}
