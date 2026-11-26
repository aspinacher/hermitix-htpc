# ADR-006: FullscreenGuard 归属与组件不回流

**状态**：已接受 ｜ **日期**：2026-11-24

## Context

core 应保持无 GTK 依赖；FullscreenGuard 因持有 gtk::ApplicationWindow 需要在 UI 层。域内专用组件不应随意提升到通用组件库。

## Decision

1. core 无 GTK：Gpu/Audio/Io Guard 在 core::guard；FullscreenGuard 归 hermitix-ui::guards::fullscreen。
2. 组件归属：域内专用组件留域内 ui/widgets/；仅当第二个域也需要时才提升入 hermitix-ui/components（需设计评审）。
3. 跨域数据仅 HomeCard 一个 DTO 可流通（COM-11 聚合）。

## Consequences

R6 规则（GTK 类型仅 ui/settings/domain）因此无例外；防止通用组件库被单域需求污染。FullscreenGuard 需通过 registry 中转申请。
