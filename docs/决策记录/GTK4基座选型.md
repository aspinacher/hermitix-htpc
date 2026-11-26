# ADR-003: GTK4 基座选型（含 libadwaita 边界）

**状态**：已接受 ｜ **日期**：2026-11-26（S1.5 收口勘误补写；原稿随 v1.0 汇编遗失，本文据 02 §2.4 选型表 1/2 复原）

## Context

五域融合客户端需单一 GUI 基座。media 域的播放器与 vision 的看图器是 libmpv/GStreamer 全屏窗口 + 自绘 CSS 皮肤的成熟生产件；服务端侧 D-5 已钦定 Rust+GTK4 技术线；候选 Iced 0.13/slint 1/Tauri 2 在窗口嵌入（全屏/手柄/CEC）与运行时体积上均有硬伤。

## Decision

- GUI 框架 = **GTK4 0.11 + libadwaita 0.7**（workspace 已锁版本）。
- 组件基座边界：**GTK4 基座为主 + libadwaita 仅用于系统明暗绑定与设置窗 + media CSS 皮肤全域**；不追求全面 libadwaita 化重写 media/vision 已上线界面。
- 组件提升纪律遵守 ADR-006「第二个域需要才提升」；域内专用组件留域内 `ui/widgets/`。
- GTK/GStreamer/MSVC 运行时捆绑策略随 MSI 分发（06 §5.2 风险 R4 跟踪）。

## Consequences

保住 media/vision 两域已生产打磨的 23.6k 行 GTK 资产（重写零业务收益 + 全量回归）；adw 与既有 Palette 混用限于「系统明暗/设置窗」两个受控入口，不形成双轨制。代价：设置窗的 adw 外观与 media CSS 皮肤存在观感断层，靠 media 皮肤优先策略缓解；组件库长期看趋保守（拒绝新框架漂移）。
