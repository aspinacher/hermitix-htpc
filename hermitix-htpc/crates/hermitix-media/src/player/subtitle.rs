//! 字幕态读取与命令（⑯轮 · Q-P21-C「C 字幕开关/循环」）。
//!
//! 关键口径：
//! - **可见性开关** = mpv `set sub-visibility yes/no`（**设值**语义 → 翻转需知道当前态 →
//!   域层自持 `sub_visible`，**成功才置态**，与 `muted` 同范式）；
//! - **轨循环** = mpv `cycle sub`（**自带切换** → 禁自持轨号；轨号以 `track-list` 回读为准）；
//! - **回读优先**：外部（mpv OSD）也可能改可见性 → 回读 `sub-visibility` 为真相校正，
//!   回读失败才回落自持（**禁猜**当前值）；
//! - **轨数文案**来自 `track-list` 统计（`type=="sub"` 的条数 + `selected` 轨序号）；
//!   解析失败 → None → 文案「字幕 --」（**禁猜**）。

use serde_json::Value;

/// 字幕轨统计（来自 mpv `track-list` 回包）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubtitleTracks {
    /// 当前选中的字幕轨序号（**1 起**；None=无选中轨）。
    pub current: Option<usize>,
    /// 字幕轨总数。
    pub total: usize,
}

/// 解析 mpv `track-list` → 字幕轨统计（纯函数，唯一真相）。
///
/// - 非数组 → None（**未知**，禁猜）；
/// - 数组中无 `type=="sub"` 条目 → None（**无字幕轨** ≠ 未知 → 也按未知处理，禁显示「0/0」误导）；
/// - `selected:true` 的字幕轨 → `current`（**1 起**序号）；多个 selected → 取**首个**（禁猜多个）。
pub fn parse_subtitle_tracks(data: &Value) -> Option<SubtitleTracks> {
    let items = data.as_array()?;
    let mut total = 0usize;
    let mut current = None;
    for item in items {
        let is_sub = item.get("type").and_then(|t| t.as_str()) == Some("sub");
        if !is_sub {
            continue;
        }
        total += 1;
        let selected = item
            .get("selected")
            .and_then(|s| s.as_bool())
            .unwrap_or(false);
        if selected && current.is_none() {
            current = Some(total);
        }
    }
    if total == 0 {
        return None;
    }
    Some(SubtitleTracks { current, total })
}

/// 解析 mpv `sub-visibility` → 可见性（纯函数；非 bool → None=未知）。
pub fn parse_sub_visibility(data: &Value) -> Option<bool> {
    data.as_bool()
}

impl super::session::MpvSession {
    /// ⑯轮（Q-P21-C）：设置字幕**可见性**（mpv `set sub-visibility yes/no`）。
    ///
    /// 写 stdin 失败 → `Err`（**禁假切换**）；**成功才置自持态**（禁状态分裂）。
    pub async fn set_subtitle_visible(&mut self, visible: bool) -> Result<(), String> {
        let flag = if visible { "yes" } else { "no" };
        self.send_command(&super::session::mpv_command_json(
            "set",
            &["sub-visibility", flag],
        ))
        .await
        .map_err(|error| error.to_string())?;
        self.sub_visible = visible;
        Ok(())
    }

    /// ⑯轮（Q-P21-C）：翻转字幕可见性（C 键；**设值**语义 → 翻转需当前态 → 域层自持）。
    ///
    /// 返回**生效后的可见性**。
    pub async fn toggle_subtitle_visible(&mut self) -> Result<bool, String> {
        let next = !self.sub_visible;
        self.set_subtitle_visible(next).await?;
        Ok(next)
    }

    /// ⑯轮（Q-P21-C）：**循环切换字幕轨**（mpv `cycle sub`——**自带切换** → 禁自持轨号）。
    pub async fn cycle_subtitle(&mut self) -> Result<(), String> {
        self.send_command(&super::session::mpv_command_json("cycle", &["sub"]))
            .await
            .map_err(|error| error.to_string())
    }

    /// ⑯轮（Q-P21-C）：读取字幕态（可见性 + 轨统计）。
    ///
    /// - **回读优先**：`sub-visibility` 回读为真相校正（外部 OSD 也可能改）；
    ///   回读失败 → 回落**自持态**（**已知**值，非猜）；
    /// - 轨统计来自 `track-list`；解析失败 → None（**未知**，禁猜）。
    pub async fn subtitle_state(&mut self) -> (Option<bool>, Option<SubtitleTracks>) {
        let visible = match self.get_property("sub-visibility").await {
            Ok(data) => parse_sub_visibility(&data),
            Err(_) => None,
        };
        let tracks = match self.get_property("track-list").await {
            Ok(data) => parse_subtitle_tracks(&data),
            Err(_) => None,
        };
        (visible.or(Some(self.sub_visible)), tracks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑯轮（Q-P21-C）：字幕轨统计（正例：混合轨列表 → 只数 sub + 定位 selected）。
    #[test]
    fn subtitle_tracks_count_only_sub_and_locate_selected() {
        let raw = serde_json::json!([
            {"id": 1, "type": "audio", "selected": true},
            {"id": 2, "type": "sub", "selected": false, "title": "简体中文"},
            {"id": 3, "type": "sub", "selected": true, "title": "English"},
            {"id": 4, "type": "sub", "selected": false, "title": "日本語"}
        ]);
        let tracks = parse_subtitle_tracks(&raw).expect("应解析出字幕轨");
        assert_eq!(tracks.total, 3, "只数 type=sub 的轨");
        assert_eq!(tracks.current, Some(2), "selected 轨序号（1 起）");
    }

    /// ⑯轮（Q-P21-C）：反例 —— 非数组 / 无字幕轨 → None（**禁猜**「0/0」）。
    #[test]
    fn subtitle_tracks_reject_non_array_and_no_sub() {
        assert_eq!(parse_subtitle_tracks(&Value::Null), None);
        assert_eq!(parse_subtitle_tracks(&Value::from(7)), None);
        assert_eq!(
            parse_subtitle_tracks(&serde_json::json!([{"id": 1, "type": "audio"}])),
            None,
            "无字幕轨 → None（禁显示 0/0 误导）"
        );
    }

    /// ⑯轮（Q-P21-C）：可见性解析（正例 + 反例：非 bool → None）。
    #[test]
    fn sub_visibility_parse_accepts_only_boolean() {
        assert_eq!(parse_sub_visibility(&Value::from(true)), Some(true));
        assert_eq!(parse_sub_visibility(&Value::from(false)), Some(false));
        assert_eq!(parse_sub_visibility(&Value::from("yes")), None);
        assert_eq!(parse_sub_visibility(&Value::Null), None);
    }
}
