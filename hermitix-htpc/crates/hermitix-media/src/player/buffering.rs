//! 缓冲态读取（㉛轮 · Q-P45）。
//!
//! 关键口径：
//! - 判据 = mpv `paused-for-cache`（手册原文：「Whether playback is paused because of
//!   waiting for the cache.」）—— **布尔「因等缓存而暂停」**；
//! - **禁用** `cache-buffering-state` 当判据：手册注明它在 **seek 期间不反映真实缓存状态**，
//!   且 100% **≠**「已完整缓存」（mpv 手册原文；经 IINA issue #5580 引用）；
//! - 读失败 → `None`（**未知**，禁猜）；**不自持**缓冲态（外部随时变 → 回读是真相源）。

impl super::session::MpvSession {
    /// ㉛轮（Q-P45）：读取「**正在缓冲**」态（mpv `paused-for-cache`）。
    ///
    /// `Some(true)` = 因等缓存而暂停（**缓冲中**）；`Some(false)` = 未在缓冲；
    /// `None` = **未知**（读失败/超时/非 bool，**禁猜**）。
    pub async fn paused_for_cache(&mut self) -> Option<bool> {
        let data = self.get_property("paused-for-cache").await.ok()?;
        super::property::parse_paused_for_cache(&data)
    }
}

#[cfg(test)]
mod tests {
    use super::super::property::parse_paused_for_cache;
    use serde_json::Value;

    /// ㉛轮（Q-P45）：缓冲态解析（正例 + 反例：非 bool → None=未知，禁猜）。
    #[test]
    fn paused_for_cache_parse_accepts_only_boolean() {
        assert_eq!(parse_paused_for_cache(&Value::from(true)), Some(true));
        assert_eq!(parse_paused_for_cache(&Value::from(false)), Some(false));
        assert_eq!(parse_paused_for_cache(&Value::from("yes")), None);
        assert_eq!(parse_paused_for_cache(&Value::Null), None);
    }
}
