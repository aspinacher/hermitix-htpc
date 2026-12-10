//! 音量**展示与取值**判据（㊻轮 · Q-P42；rule-22 按主题拆分）。
//!
//! 口径：
//! - 播放器页音量滑杆值域 = **0~100 百分比**（与 mpv `set volume N` 同源，⑳轮 Q-P21）；
//! - 滑杆是**浮点**（gtk4 Scale）→ 转音量整数须**四舍五入**（**禁直接截断**：
//!   拖到 49.6 不应变 49）；越界**钳制**；非有限值（NaN/Inf）→ **0**（禁编造）；
//! - 判据唯一真相在此；UI 只传滑杆原值，app 侧转音量后由 mpv 命令即事实回显真值。

/// 滑杆浮点值 → 音量百分比（纯函数，唯一真相）。
///
/// - `raw` 非有限（NaN / ±Inf）→ `0`（**禁编造**）；
/// - 越界 → 钳到 `0~100`；
/// - 其余 → 四舍五入取整（**禁截断**）。
pub fn volume_from_slider(raw: f64) -> u8 {
    if !raw.is_finite() {
        return 0;
    }
    let clamped = raw.clamp(0.0, 100.0);
    clamped.round() as u8
}

/// 音量百分比 → 滑杆浮点值（纯函数；回填滑杆用，避免 UI 自行换算）。
pub fn slider_from_volume(volume: u8) -> f64 {
    f64::from(volume.min(100))
}

#[cfg(test)]
mod tests {
    /// 滑杆取值（正例：四舍五入；反例：越界钳制 + 非有限兜底 + 禁截断）。
    #[test]
    fn volume_from_slider_rounds_clamps_and_rejects_non_finite() {
        assert_eq!(super::volume_from_slider(50.0), 50);
        // 反例：禁截断（49.6 → 50，不是 49）。
        assert_eq!(super::volume_from_slider(49.6), 50);
        assert_eq!(super::volume_from_slider(49.4), 49);
        // 反例：越界钳制。
        assert_eq!(super::volume_from_slider(-10.0), 0);
        assert_eq!(super::volume_from_slider(150.0), 100);
        // 反例：非有限 → 0（禁编造）。
        assert_eq!(super::volume_from_slider(f64::NAN), 0);
        assert_eq!(super::volume_from_slider(f64::INFINITY), 0);
        // 回填对称（浮点 → 整数 → 浮点）。
        assert_eq!(super::slider_from_volume(80), 80.0);
        assert_eq!(super::slider_from_volume(255), 100.0);
    }
}
