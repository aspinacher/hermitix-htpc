// vision timeline month grouping (rule-22 split)
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// 时间线分组小节（年月分组标题；组内沿用传入序——输入已按置顶+时间倒序）。
#[derive(Debug, Clone, PartialEq)]
pub struct MonthSection {
    /// `YYYY-MM` 分组标题（taken_at 前 7 字符；无 taken_at 的照片归 `undated`）。
    pub month: String,
    pub photo_ids: Vec<String>,
}

/// taken_at → 年月分组键（`YYYY-MM`；None/空/长度不足 → `undated`）。
/// D23：`s[..7]` 裸字节切片在 taken_at 前 7 字节跨多字节字符边界时 panic
/// （utf-8 切片 panic 面；taken_at 数据来自本地缓存投影、公开 API 输入域不可假设
/// 恒为 ASCII 时间戳）→ 改 `get(..7)` Option 语义：非字符边界/长度不足均落
/// `undated` 兜底，不炸时间线渲染。
pub fn month_key(taken_at: Option<&str>) -> String {
    taken_at
        .filter(|s| s.len() >= 7)
        .and_then(|s| s.get(..7))
        .map(str::to_string)
        .unwrap_or_else(|| "undated".to_string())
}

/// 本地分页结果 → 年月分组（同月聚合单节；组间按首次出现序——置顶行可能跨月，
/// UI 层按 list_taken_dates 吸附锚重排序）。
pub fn group_by_month(rows: &[db::photos::PhotoBrief]) -> Vec<MonthSection> {
    let mut out: Vec<MonthSection> = Vec::new();
    for r in rows {
        let key = month_key(r.taken_at.as_deref());
        if let Some(sec) = out.iter_mut().find(|s| s.month == key) {
            sec.photo_ids.push(r.id.clone());
        } else {
            out.push(MonthSection {
                month: key,
                photo_ids: vec![r.id.clone()],
            });
        }
    }
    out
}
