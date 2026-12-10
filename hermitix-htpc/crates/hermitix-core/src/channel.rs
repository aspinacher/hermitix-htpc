//! 客户端**渠道**判据（㊴轮 · Q-P50a；rule-22 按主题拆分）。
//!
//! 渠道 = app 的 **feature 组合**（app 是唯一 feature hub）：
//! - `minimal` = media；
//! - `standard` = media + vision + lobby；
//! - `full` = media + vision + music + book + lobby + office + learn。
//!
//! 判据唯一真相在此；app 侧按 `cfg` 传入各域是否编译进来（**禁运行期反射**：
//! 运行期反射会与 feature 门不一致）。UI 只呈现注入值（UI crate 无 app feature → 不可自判）。

/// 客户端渠道名（纯函数；未知组合 → `custom`（诚实：不猜））。
///
/// 判据顺序：**full → standard → minimal → custom**（渠道是**嵌套**的：
/// full 含 standard 的域，standard 含 minimal 的域 → 取域集最大者）。
pub fn channel_label(
    media: bool,
    vision: bool,
    music: bool,
    book: bool,
    office: bool,
    learn: bool,
    lobby: bool,
) -> &'static str {
    if media && vision && music && book && office && learn && lobby {
        "full"
    } else if media && vision && lobby {
        "standard"
    } else if media && !vision && !music && !book && !office && !learn && !lobby {
        // minimal = **仅** media（其余域全关）→ 多出任一域即不冒充 minimal。
        "minimal"
    } else {
        "custom"
    }
}

#[cfg(test)]
mod tests {
    /// 渠道判据（正例三档 + 反例：域集不匹配 → `custom`，禁猜）。
    #[test]
    fn channel_label_covers_known_and_unknown_sets() {
        assert_eq!(
            super::channel_label(true, true, true, true, true, true, true),
            "full"
        );
        assert_eq!(
            super::channel_label(true, true, false, false, false, false, true),
            "standard"
        );
        assert_eq!(
            super::channel_label(true, false, false, false, false, false, false),
            "minimal"
        );
        // 反例：无 media → 不冒充 minimal（诚实 custom）。
        assert_eq!(
            super::channel_label(false, true, false, false, false, false, true),
            "custom"
        );
        // 反例：域集超出 known 组合 → custom（禁猜渠道名）。
        assert_eq!(
            super::channel_label(true, true, true, false, false, false, false),
            "custom"
        );
    }
}
