//! 客户端**导出**落盘判据（㊾轮 · Q-P50c 日志导出；rule-22 按主题拆分）。
//!
//! 口径：
//! - 落盘目录 = **Profile 数据目录下的 `logs/`**（与各域 `cache/<域>/` 约定同构）；
//! - 文件名 = `hermitix-{stamp}.log`（`stamp` = `YYYYMMDD-HHMMSS`）→ 多次导出**并存不覆盖**；
//! - **客户端不代开**（导出只写文件 + 回显路径；打开文件 = 桌面集成，见 Q-P30b 待裁决）；
//! - `stamp` 由调用方给出（**时间来源在 app 层**）→ 本模块只做**格式与路径**判据。

/// 日志导出**时间戳**格式（纯函数；**epoch 秒**十进制，供文件名使用）。
///
/// 口径（㊾轮）：用 **epoch 秒**而非「年-月-日 时:分:秒」——
/// 客户端**无**本地日期时间转换 API（手写 civil-date 换算易错）→ **epoch 秒**免换算、
/// **单调可排序**、**零非法值**（`u64` 恒合法）。
pub fn export_stamp(epoch_secs: u64) -> String {
    epoch_secs.to_string()
}

/// 日志导出**落盘路径**（纯函数，唯一真相）：`{profile_dir}/logs/hermitix-{stamp}.log`。
///
/// - `profile_dir` = Profile 数据目录（`hermitix_core::profile::Profile::dir()`）；
/// - 目录固定为 `logs/`（**禁**写到工作区外、禁散落根目录）。
pub fn log_export_path(profile_dir: &std::path::Path, stamp: &str) -> std::path::PathBuf {
    profile_dir
        .join("logs")
        .join(format!("hermitix-{stamp}.log"))
}

/// 日志导出**目录**（纯函数）：`{profile_dir}/logs/`。
pub fn log_export_dir(profile_dir: &std::path::Path) -> std::path::PathBuf {
    profile_dir.join("logs")
}

#[cfg(test)]
mod tests {
    /// 导出路径判据（正例：目录 + 文件名 + epoch 戳；反例：epoch 0 → 仍合法文件名，零 panic）。
    #[test]
    fn export_path_and_stamp_follow_fixed_contract() {
        assert_eq!(super::export_stamp(1_725_900_005), "1725900005");
        // 反例：epoch 0 仍是合法时间戳（禁编造、禁 panic）。
        assert_eq!(super::export_stamp(0), "0");
        // 路径：{profile_dir}/logs/hermitix-{stamp}.log（多次导出并存 -> 不覆盖）。
        let path = super::log_export_path(
            std::path::Path::new("/data/dad"),
            &super::export_stamp(1_725_900_005),
        );
        assert_eq!(
            path,
            std::path::PathBuf::from("/data/dad/logs/hermitix-1725900005.log")
        );
        assert_eq!(
            super::log_export_dir(std::path::Path::new("/data/dad")),
            std::path::PathBuf::from("/data/dad/logs")
        );
    }
}
