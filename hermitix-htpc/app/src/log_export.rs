//! 客户端**日志导出**桥（㊾轮 · Q-P50c；rule-22 按主题拆分；app/src/main.rs 母册留指针）。
//!
//! 内容：把内存日志（UI 层 `LogPanel`）写成 Profile 数据目录下的 `logs/hermitix-{epoch}.log`。
//!
//! 关键口径：
//! - **纯写文件 + 回显路径**：**不代开**（打开文件 = 桌面集成，见 Q-P30b 待裁决）；
//! - 落盘路径判据落 **core**（`hermitix_core::export`：目录 + 文件名 + epoch 戳）；
//! - app 层**零 UI 依赖**（日志文本由调用方传入 → 本模块只管写文件）；
//! - 写失败 → **显式错误**（禁静默、禁假成功）。

use std::path::{Path, PathBuf};

/// 写日志导出文件（返回落盘路径）。
///
/// - `profile_dir`：Profile 数据目录（`hermitix_core::profile::Profile::dir()`）；
/// - `lines`：日志行（UI 层 `LogPanel::lines_text()` 的结果）；
/// - 目录不存在 → **自动创建**；写失败 → **显式错误**（含原因）。
pub(super) fn write_log_export(profile_dir: &Path, lines: &[String]) -> Result<PathBuf, String> {
    let stamp = hermitix_core::export::export_stamp(now_epoch_secs());
    let dir = hermitix_core::export::log_export_dir(profile_dir);
    std::fs::create_dir_all(&dir).map_err(|error| format!("日志导出目录创建失败：{error}"))?;
    let path = hermitix_core::export::log_export_path(profile_dir, &stamp);
    let mut body = String::new();
    for line in lines {
        body.push_str(line);
        body.push('\n');
    }
    std::fs::write(&path, body.as_bytes()).map_err(|error| format!("日志导出写入失败：{error}"))?;
    Ok(path)
}

/// 日志导出**回调工厂**（app 入口只调本 fn → R5 薄入口；写文件能力留在本模块）。
///
/// 闭包捕获 Profile 数据目录 → 写入 `{dir}/logs/hermitix-{epoch}.log` → 返回落盘路径。
pub(super) fn log_export_callback(
    profile_dir: &Path,
) -> impl Fn(Vec<String>) -> Result<String, String> + 'static {
    let dir = profile_dir.to_path_buf();
    move |lines: Vec<String>| {
        let path = write_log_export(&dir, &lines)?;
        Ok(path.display().to_string())
    }
}

/// 诊断报告**回调工厂**（㊺轮 · Q-P50d；与日志导出同主题 → 共用本模块）。
///
/// 落盘：`{profile_dir}/logs/hermitix-diagnostic-{epoch}.txt`（**纯文本**：ZIP 打包需新增 zip 依赖 →
/// 规则 3 三重门待批，登记待补）；内容 = `core::diagnostic::diagnostic_summary`（**已过脱敏过滤器**）。
pub(super) fn diagnostic_export_callback(
    profile_dir: &Path,
    facts: hermitix_core::diagnostic::DiagnosticFacts,
) -> impl Fn() -> Result<String, String> + 'static {
    let dir = profile_dir.to_path_buf();
    move || {
        let stamp = hermitix_core::export::export_stamp(now_epoch_secs());
        let target = hermitix_core::export::log_export_dir(&dir)
            .join(format!("hermitix-diagnostic-{stamp}.txt"));
        std::fs::create_dir_all(target.parent().unwrap_or(Path::new(".")))
            .map_err(|error| format!("诊断报告目录创建失败：{error}"))?;
        let summary = hermitix_core::diagnostic::diagnostic_summary(&facts);
        std::fs::write(&target, summary.as_bytes())
            .map_err(|error| format!("诊断报告写入失败：{error}"))?;
        Ok(target.display().to_string())
    }
}

/// 当前 epoch 秒（写失败时返回 0 → 文件名 `hermitix-0.log`；**禁 panic**）。
fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// 日志导出落盘（正例：写文件 + 目录创建 + 返回路径；反例：空日志也写文件（头部为空））。
    #[test]
    fn write_log_export_creates_file_and_returns_path() {
        // R8：禁 OS 临时目录 → 走 **hermitix-core 的政策目录**（`tmp::unique`）。
        let temp = hermitix_core::tmp::unique("log-export");
        let lines = vec!["2026-07-10 12:00:00 INFO 启动".to_string()];
        let path = super::write_log_export(&temp, &lines).expect("导出应成功");
        assert!(path.exists(), "导出文件应存在");
        let body = std::fs::read_to_string(&path).expect("应可读");
        assert!(body.contains("启动"), "内容应含日志行：{body}");
        assert!(
            path.starts_with(temp.join("logs")),
            "应落在 logs/ 目录：{path:?}"
        );
        let _ = std::fs::remove_dir_all(&temp);
    }
}
