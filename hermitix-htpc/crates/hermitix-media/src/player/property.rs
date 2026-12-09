//! mpv property 读取通道（⑫轮 · Q-P16：缓冲段 + 章节标记的数据面）。
//!
//! 协议：mpv JSON IPC 的 `get_property <name>` 命令带 `request_id` →
//! 回包 `{"data":<值>,"request_id":N}`（无 `error`/`event` 键）。
//!
//! 纪律：
//! - 回包按 **request_id 归位**（禁按到达顺序猜——并发读多个 property 时会串包）；
//! - **超时即 Err**（禁无限等；超时常量 = `PROPERTY_READ_TIMEOUT`，待真机复跑后按实测调整）；
//! - property 名与语义**域层唯一真相**（禁 app/UI 各自拼 property 名）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// ㉕轮（Q-P38）：**按名 property 观察槽**（property-change 事件用；**无 request_id**）。
///
/// 与 request_id 槽**并存、职责不同**：
/// - request_id 槽：服务 `get_property` 的**回包**（按 request_id 归位，⑫轮）；
/// - 按名槽：服务 `property-change` **事件**（按 property 名归位，本轮）。
pub type PropertyWatchSlots = Arc<Mutex<HashMap<String, Value>>>;

/// 写入按名观察槽（读线程写；同名覆盖为最新值）。
pub fn fill_watch_slot(slots: &PropertyWatchSlots, name: &str, data: Value) {
    let mut guard = slots.lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(name.to_string(), data);
}

/// 读取按名观察槽的**最新值**（不消费；事件是状态流，保留最新值更贴语义）。
pub fn watch_slot_value(slots: &PropertyWatchSlots, name: &str) -> Option<Value> {
    let guard = slots.lock().unwrap_or_else(|e| e.into_inner());
    guard.get(name).cloned()
}

/// ㉛轮（Q-P45）：解析 mpv `paused-for-cache` → **正在缓冲**态（纯函数）。
///
/// mpv 手册原文：「Whether playback is paused because of waiting for the cache.」
/// 非 bool → None（**未知**，禁猜）。
pub fn parse_paused_for_cache(data: &Value) -> Option<bool> {
    data.as_bool()
}

/// property 读取等待槽（一次一槽；回包按 request_id 归位）。
#[derive(Debug, Clone)]
pub struct PropertySlot {
    /// 回包数据（None=尚未回包）。
    pub data: Option<Value>,
}

/// property 槽集合（会话内共享；读线程写、读方法等）。
pub type PropertySlots = Arc<Mutex<HashMap<i64, PropertySlot>>>;

/// property 读取超时（秒）：> 1s tick，< 15s 心跳；超时即 Err（禁无限等）。
///
/// ⑫轮取 3s（待真机复跑后按实测调整，登记 Q-P20）。
pub const PROPERTY_READ_TIMEOUT_SECS: u64 = 3;

/// 会话内 request_id 分配（纯函数式判据：单调递增，从 1 起）。
pub fn next_request_id(current: i64) -> i64 {
    current + 1
}

/// 取回并移除等待槽（回包归位；未命中 → None，即**无主回包**，丢弃）。
pub fn take_slot(slots: &PropertySlots, request_id: i64) -> Option<Value> {
    let mut guard = slots.lock().unwrap_or_else(|e| e.into_inner());
    guard.remove(&request_id).and_then(|slot| slot.data)
}

/// 写入回包数据到等待槽（无主回包 → false，**禁凭空造槽**）。
pub fn fill_slot(slots: &PropertySlots, request_id: i64, data: Value) -> bool {
    let mut guard = slots.lock().unwrap_or_else(|e| e.into_inner());
    match guard.get_mut(&request_id) {
        Some(slot) => {
            slot.data = Some(data);
            true
        }
        None => false,
    }
}

/// 注册等待槽（发命令前登记；返回 request_id）。
pub fn register_slot(slots: &PropertySlots, request_id: i64) {
    let mut guard = slots.lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(request_id, PropertySlot { data: None });
}

/// 清理等待槽（读取超时/失败后清理，**禁留孤儿槽**）。
pub fn clear_slot(slots: &PropertySlots, request_id: i64) {
    let mut guard = slots.lock().unwrap_or_else(|e| e.into_inner());
    guard.remove(&request_id);
}

/// ⑳四轮（Q-P36）：mpv `fullscreen` property 解析（纯函数，与 `parse_cache_seconds` 同构）。
///
/// JSON `true`/`false` → `Some(bool)`；其他（数值/字符串/null/缺）→ `None`（**未知**，禁猜）。
pub fn parse_fullscreen(data: &Value) -> Option<bool> {
    data.as_bool()
}

/// 缓冲秒数解析（纯函数）：mpv `cache-duration` 为秒数浮点；
///
/// - 非数值 / 负值 / 非有限 → None（**禁猜缓冲**）；
/// - 否则取整秒（UI 粒度）。
pub fn parse_cache_seconds(data: &Value) -> Option<i64> {
    let seconds = data.as_f64()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(seconds.floor() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑫轮：request_id 单调递增（纯函数判据）。
    #[test]
    fn request_id_increments_monotonically() {
        assert_eq!(next_request_id(0), 1);
        assert_eq!(next_request_id(1), 2);
        assert_eq!(next_request_id(41), 42);
    }

    /// ⑫轮：回包按 request_id 归位（正例）+ 无主回包丢弃（反例，禁凭空造槽）。
    #[test]
    fn slots_route_by_request_id() {
        let slots: PropertySlots = Arc::new(Mutex::new(HashMap::new()));
        register_slot(&slots, 7);
        assert!(fill_slot(&slots, 7, Value::from(12.5)), "已登记槽应命中");
        assert_eq!(take_slot(&slots, 7), Some(Value::from(12.5)));
        // 反例：无主回包 → 不造槽（丢弃）。
        assert!(!fill_slot(&slots, 99, Value::from(1.0)));
        assert_eq!(take_slot(&slots, 99), None);
    }

    /// ⑫轮：缓冲秒数解析（正例 + 反例：非数值/负值/非有限 → None，禁猜缓冲）。
    #[test]
    fn cache_seconds_parse_rejects_garbage() {
        assert_eq!(parse_cache_seconds(&Value::from(12.7)), Some(12));
        assert_eq!(parse_cache_seconds(&Value::from(0.0)), Some(0));
        assert_eq!(parse_cache_seconds(&Value::from(-1.0)), None);
        assert_eq!(parse_cache_seconds(&Value::from("n/a")), None);
        assert_eq!(parse_cache_seconds(&Value::Null), None);
    }

    /// ㉔轮（Q-P36）：fullscreen 解析（正例 bool + 反例：非 bool → None，禁猜全屏态）。
    #[test]
    fn fullscreen_parse_rejects_non_boolean() {
        assert_eq!(parse_fullscreen(&Value::from(true)), Some(true));
        assert_eq!(parse_fullscreen(&Value::from(false)), Some(false));
        // 反例：非 bool → None（**未知**，不得回落「非全屏」= 假状态）。
        assert_eq!(parse_fullscreen(&Value::from(1)), None);
        assert_eq!(parse_fullscreen(&Value::from("yes")), None);
        assert_eq!(parse_fullscreen(&Value::Null), None);
    }
}
