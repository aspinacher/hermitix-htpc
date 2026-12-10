//! 下载**判重口径**（㊸轮 · Q-P31；rule-22 按主题拆分）。
//!
//! 背景：落盘路径由 `download_file_name(media_id, format)` 派生 → **同一 media_id 的
//! 重复发起会得到同一 dest_path** → 引擎内两个任务**竞写同一 `.part`/`.part.meta`**
//! （域层 `downloads.rs` 注释已明写该竞态）。本模块给出**唯一判据**：
//! **同一 media_id 已有进行中任务（排队/运行/暂停）→ 拒绝重复入队**。
//!
//! 口径：
//! - 「进行中」含 **Paused**（暂停任务仍占着 `.part` → 重复入队必冲突）；
//! - `Done` / `Failed` 为终态 → **不判重**（是否允许重下=**产品语义**，待裁决）；
//! - 禁用**标题**判重（不同条目可能同名 → 误判）。

/// 下载任务状态（判重用；与引擎 `DownloadState` 解耦 → core 零依赖 net）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTaskState {
    /// 排队中。
    Queued,
    /// 运行中。
    Running,
    /// 已暂停（**仍占用目标路径** → 参与判重）。
    Paused,
    /// 已完成（终态）。
    Done,
    /// 已失败（终态）。
    Failed,
}

impl DownloadTaskState {
    /// 是否为**进行中**（含暂停）→ 参与判重。
    pub fn is_active(self) -> bool {
        matches!(
            self,
            DownloadTaskState::Queued | DownloadTaskState::Running | DownloadTaskState::Paused
        )
    }

    /// 状态中文文案（展示用；**禁解析 message 取态**）。
    pub fn label(self) -> &'static str {
        match self {
            DownloadTaskState::Queued => "排队中",
            DownloadTaskState::Running => "下载中",
            DownloadTaskState::Paused => "已暂停",
            DownloadTaskState::Done => "已完成",
            DownloadTaskState::Failed => "已失败",
        }
    }
}

/// 判重命中项（同一 media_id 的进行中任务）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadDuplicate {
    /// 已有任务 id（供提示文案「任务 X 已在下载」）。
    pub task_id: String,
    /// 已有任务状态。
    pub state: DownloadTaskState,
}

/// 判重判据（纯函数，唯一真相）：同一 `media_id` 已有**进行中**任务 → 返回命中项。
///
/// - `existing` = 引擎快照中的任务（**只取** id / media_id / state 三项）；
/// - 命中多个时取**第一个**（引擎快照按入队顺序 → 最早者）；
/// - 无 media_id 的任务（未携带）**跳过**（禁用标题等弱键兜底）。
pub fn download_dedup_hit(
    media_id: &str,
    existing: &[(String, Option<String>, DownloadTaskState)],
) -> Option<DownloadDuplicate> {
    existing
        .iter()
        .find(|(_, existing_media_id, state)| {
            existing_media_id.as_deref() == Some(media_id) && state.is_active()
        })
        .map(|(task_id, _, state)| DownloadDuplicate {
            task_id: task_id.clone(),
            state: *state,
        })
}

/// 判重命中时的**提示文案**（纯函数；显式回显，禁静默拒绝）。
pub fn download_dedup_message(duplicate: &DownloadDuplicate) -> String {
    format!(
        "该条目已在下载队列中（任务 {} · {}）· 请勿重复发起",
        duplicate.task_id,
        duplicate.state.label()
    )
}

/// 完成行**落盘提示**（纯函数，唯一真相）：有路径 → 展示路径 + 「请在文件管理器中查看」；
/// 无路径 → 仅「已完成」（**禁编造路径**）。
///
/// 口径（㊺轮 · Q-P30 A1）：
/// - **客户端不代开**（不把用户文件交给外部程序 → 不新增进程外逃逸口）；
/// - 只**诚实展示**落盘路径，让用户自行在文件管理器中查看；
/// - 路径来自引擎快照（真实落盘路径），**非编造**。
pub fn download_done_hint(dest_path: Option<&str>) -> String {
    match dest_path.map(str::trim).filter(|value| !value.is_empty()) {
        Some(path) => format!("已完成 · {path}（请在文件管理器中查看）"),
        None => "已完成".to_string(),
    }
}

/// 目标文件**已存在**时的提示文案（纯函数；显式回显，禁静默失败）。
///
/// 口径（㊽轮 · Q-P31b 安全底线）：
/// - **不覆盖**既有已完成文件（引擎层兜底：目标存在 → 显式失败）；
/// - app 层**发起前**先探测 → 提前告知（避免白下载一遍才失败）；
/// - 「是否允许并存重下（另存新文件名）」= **产品语义** → 待裁决（禁自定）。
pub fn download_target_exists_message(dest_path: &str) -> String {
    format!("目标文件已存在（不覆盖）：{dest_path} · 请先重命名或删除后再发起")
}

#[cfg(test)]
mod tests {
    /// 判重判据（正例：排队/运行/暂停命中；反例：终态不命中 + media_id 不同不命中 + 无 media_id 跳过）。
    #[test]
    fn dedup_hit_covers_active_states_and_skips_terminal() {
        let existing = vec![
            (
                "t1".to_string(),
                Some("m1".to_string()),
                super::DownloadTaskState::Done,
            ),
            (
                "t2".to_string(),
                Some("m2".to_string()),
                super::DownloadTaskState::Running,
            ),
            (
                "t3".to_string(),
                Some("m1".to_string()),
                super::DownloadTaskState::Paused,
            ),
            ("t4".to_string(), None, super::DownloadTaskState::Running),
        ];
        // 反例：已完成（DONE）不参与判重 → 命中的应是 m1 的**暂停**任务 t3。
        let hit = super::download_dedup_hit("m1", &existing).expect("应命中暂停任务");
        assert_eq!(hit.task_id, "t3");
        assert_eq!(hit.state, super::DownloadTaskState::Paused);
        // 反例：media_id 不同 → 不命中。
        assert_eq!(super::download_dedup_hit("m9", &existing), None);
        // 反例：空队列 → 不命中。
        assert_eq!(super::download_dedup_hit("m1", &[]), None);
    }

    /// 完成行落盘提示（正例：有路径 → 路径 + 提示；反例：无路径 → 禁编造路径）。
    #[test]
    fn done_hint_shows_real_path_only() {
        assert_eq!(
            super::download_done_hint(Some("/cache/media/m1.mkv")),
            "已完成 · /cache/media/m1.mkv（请在文件管理器中查看）"
        );
        assert_eq!(super::download_done_hint(None), "已完成");
        assert_eq!(super::download_done_hint(Some("  ")), "已完成");
    }

    /// 目标已存在提示（正例：含路径与处置指引；反例：**禁**自动改名/并存——那是产品语义）。
    #[test]
    fn target_exists_message_states_no_overwrite() {
        let message = super::download_target_exists_message("/cache/media/m1.mkv");
        assert!(message.contains("不覆盖"));
        assert!(message.contains("/cache/media/m1.mkv"));
        assert!(message.contains("重命名") || message.contains("删除"));
    }

    /// 状态文案（正例三态 + 反例：终态文案）。
    #[test]
    fn state_labels_cover_all_states() {
        assert_eq!(super::DownloadTaskState::Queued.label(), "排队中");
        assert_eq!(super::DownloadTaskState::Running.label(), "下载中");
        assert_eq!(super::DownloadTaskState::Paused.label(), "已暂停");
        assert_eq!(super::DownloadTaskState::Done.label(), "已完成");
        assert_eq!(super::DownloadTaskState::Failed.label(), "已失败");
        // 反例：终态**不**参与判重。
        assert!(!super::DownloadTaskState::Done.is_active());
        assert!(!super::DownloadTaskState::Failed.is_active());
        // 提示文案含任务 id 与状态（显式回显，禁静默）。
        let message = super::download_dedup_message(&super::DownloadDuplicate {
            task_id: "t3".to_string(),
            state: super::DownloadTaskState::Paused,
        });
        assert!(message.contains("t3"));
        assert!(message.contains("已暂停"));
    }
}
