# 架构重构方案 · 第 3 部分：8 个 ADR 逐条裁决

## 3.0 前置事实：决策记录目录的文档缺陷（先取证，再裁决）

`docs/决策记录/` 共 8 个文件，但经逐文件核对（head -c 300 每文件原文比对）：

| 文件名 | 文件实际内容 | 是否匹配 |
|---|---|---|
| CEC走系统事件层与卸载数据保留.md | ADR-008（CEC/HKCU/卸载保留） | 匹配 |
| FullscreenGuard归属与组件不回流.md | ADR-006 | 匹配 |
| 渠道差异用功能可见性开关.md | ADR-007 | 匹配 |
| 跨模块通信仅四通道.md | ADR-005 | 匹配 |
| **域懒加载与生命周期.md** | **ADR-008 内容（重复）** | **错位** |
| **多Profile物理隔离.md** | **ADR-007 内容（重复）** | **错位** |
| **融合方案.md** | **ADR-005 内容（重复）** | **错位** |
| **资源互斥策略.md** | **ADR-006 内容（重复）** | **错位** |

- 即：**仅存在 ADR-005~008 四份独立决策**；docs/README.md 声称「ADR 决策记录：adr-001~008 独立文件」与实际不符；**ADR-001~004 缺失**（从架构设计/代码结构反推，001~004 应覆盖：单实例锁与唤醒、panic 落盘、GTK4+libadwaita 选型、本地存储选型等，结论其实已存在于代码与方案中，只是没有 ADR 记录）。
- 影响与处置：不影响下述裁决（裁决按「文件名语义 + 融合方案/架构设计对应章节」作出）；建议 PM 侧补写 ADR-001~004 或删改 README 索引——属文档治理，不阻塞架构开工。

下文按 8 个文件名逐一裁决。

---

## ADR-001 单实例锁与第二实例唤醒（文件缺失，按架构设计/代码结构裁决）

- **裁决：维持（设计），修订（端口分配细节）。**
- 设计：单实例 + 第二实例唤醒既有窗口——三个客户端全部如此（media main.rs:55-82、vision main.rs:76-106、lobby main.rs:38-95），用户也已裁定（vision main.rs:15 注释「用户裁定：hermitix 桌面客户端一律单实例」），无异议。
- 修订：机制统一为 **TCP 端口锁**（47830 基座 + hash(profile)%1000）。被否备选：lobby 的锁文件+PID+FindWindowW 标题唤起——Windows-only 内联 unsafe FFI，维护面大，且窗口未创建时标题匹配失效；其「PID 存活探测」思想保留为端口占用异常时的兜底补偿。
- 新增约束：**旧客户端端口 47830(vision)/47831(media) 与新端口公式必须错开**——迁移共存期新旧客户端并行运行，同 hash 落点撞端口会误判「已在运行」。取值【待确认 #3】。

## ADR-002 panic 落盘与可观测（文件缺失，按代码结构裁决）

- **裁决：维持（设计），修订（实现取 vision 版）。**
- 依据：media/vision main.rs 均已落地；`#![cfg_attr(not(debug_assertions), windows_subsystem="windows")]` 下控制台不可见，落盘是唯一留痕手段（vision main.rs:20 注释）。统一后 core::panic 采用 vision 实现：链式保留默认 hook + `Backtrace::force_capture()` + 时间戳（media 版无 backtrace，信息量不足）。
- 修订：log_app（vision main.rs:49 app.log）并入 tracing 结构化日志（domain/trace_id 字段，代码结构.md §7-4），不再自造文件格式；panic.log 保留（与 §1.3「panic 落盘」指标对齐）。
- 兼容性：`[profile.release] panic="abort"`（hermitix-htpc/Cargo.toml:63）下 hook 仍会在 abort 前执行——落盘有效，维持。

## ADR-003 GUI 框架：GTK4 + libadwaita（文件缺失，按服务端 D-5 裁决）

- **裁决：维持。**
- 依据链：hermitix-htpc-server/docs/03-架构方案.md D-5「客户端长期统一 Rust+GTK4」（用户已确认不再讨论）；三个客户端 23.6k 行 GTK 资产不可移植；hermitix-htpc/Cargo.toml 已锁 gtk4 0.11 / libadwaita 0.7。
- 修订（边界收敛）：**否决「全面 libadwaita 化重写 media/vision 界面」**。media 是纯 GTK4 + 自绘 CSS（无 adw）、lobby 已是 adw 组件——两个都已生产打磨。统一方案：GTK4 基座；adw 仅承担「跟随系统明暗（StyleManager）+ 设置/关于窗口」；全域皮肤继续用 media 的 CSS Palette（Dark/Light/Ocean，lobby 已逐字节同源）；组件提升遵守 ADR-006 的「第二个域需要才提升」。
- 备选否决详见 arch-05（Iced/Tauri/slint 全部否决，附理由）。

## ADR-004 本地存储：rusqlite + r2d2（文件缺失，按 Cargo.toml 裁决）

- **裁决：维持。**
- 依据：hermitix-htpc/Cargo.toml:44-46 已锁 rusqlite 0.29(bundled)+r2d2 0.8+r2d2_sqlite 0.23；media 生产验证；bundled 特性消除系统 SQLite 分发依赖（单人运维 + MSI 打包的关键简化）。
- 修订：**lobby 域 hermit-db（1,115 行，sqlx 0.8）重写为 rusqlite**——SQL 文本约 90% 可平移（schema + 查询语句不变，sqlx 宏/FromRow 改 rusqlite params + 手工映射）。被否备选见 arch-05（sled/redb、sqlx 全栈统一均否决）。

## ADR-005 跨模块通信仅四通道 — **维持 + 小修订**

- 四通道（UiMsg / DomainEvent 三变体 / Config watch / WsClient）维持：media/vision 的 async-channel 模型已验证（25 处引用）；封闭集使数据流可枚举可审计。
- 修订 1：明确**域 crate 内部**不受此限（lobby 的 db_actor/mpsc 可继续存在于 hermitix-lobby 内），R1/R2 只管 crate 边界。
- 修订 2：DomainEvent 封闭集起步保留，补「新增变体必须走 ADR-005 修订流程」的既有约定说明即可（原文已有，补落地模板指向）。
- 落地成本提示：lobby 的 UI 消息机制（std mpsc）需重接到统一 UiMsg——这是 lobby 域迁移的既定工作量，非设计缺陷。

## ADR-006 FullscreenGuard 归属 ui 层 + 组件不回流 — **维持 + 修文档**

- 决策正确且必要：core 保持无 GTK（R6：GTK 类型仅 ui/settings/domain 三层）；FullscreenGuard 因持 gtk::ApplicationWindow 必须归 ui（代码结构.md §2.4 已如此）；「组件第二个域需要才提升」防止通用库被单域需求污染。
- **修文档**：架构设计.md §2.3 的 guard.rs 代码样例把 FullscreenGuard（持 `gtk::ApplicationWindow`）写进了 `core::guard`——与 ADR-006、代码结构.md §2.4 自相矛盾。处置：按 ADR-006 修订 §2.3 样例（文档侧修正，架构结论不变）。
- 跨域数据仅 HomeCard 一个 DTO 可流通（COM-11 聚合）维持，与四通道不冲突。

## ADR-007 渠道差异用功能可见性开关而非分叉二进制 — **维持**

- 单一二进制消除渠道测试面翻倍，正确；「功能转正=翻开关+发布说明」可执行。
- 落地对齐：与融合方案 §7 的 features 表合并解释——minimal 走 features 裁剪（体积目标 45MB），stable/beta/nightly 编译 full + `config.experiments.music_enabled/book_enabled` 控制可见性（见 arch-02 §2.2-10）。
- 后果接受：设置页新增实验性区块（COM-03 Section）工作量计入 hermitix-settings 新写预算。

## ADR-008 CEC 走系统事件层 / 自启用 HKCU Run / 卸载保留用户数据 — **维持 + 小修订**

- 维持：CEC MVP 消费系统键盘/媒体键事件（libCEC 需 Pulse-Eight 适配器、多数家庭无硬件）；HKCU Run 零权限；kiosk 自绘无边框窗；MSI 卸载保留 %LOCALAPPDATA%——全部与多 Profile 物理隔离设计自洽（卸载不动 profiles/，彻底清除走设置页显式动作）。
- 小修订：单实例锁按 ADR-001 裁决统一为 TCP 端口方案（lobby 的 FindWindowW 标题唤起能力并入为核心锁之外的唤醒兜底）；CEC 双向控制延后 P2 不变。

## 裁决汇总

| ADR | 裁决 | 关键动作 |
|---|---|---|
| 001 单实例锁（缺失） | 维持设计/修订端口 | TCP 47830 基座 + profile 哈希，避开旧端口段【待确认 #3】 |
| 002 panic 落盘（缺失） | 维持/取 vision 版实现 | 链式 hook + backtrace + tracing 结构化 |
| 003 GUI 框架（缺失） | 维持 | 否决全面 libadwaita 重写；adw 仅系统明暗/设置窗 |
| 004 本地存储（缺失） | 维持 | lobby sqlx→rusqlite 重写（SQL 90% 平移） |
| 005 四通道 | 维持+小修订 | 域内部件不受限；lobby mpsc→UiMsg 改造入预算 |
| 006 FullscreenGuard/组件 | 维持+修文档 | 架构设计.md §2.3 样例改正 |
| 007 渠道开关 | 维持 | 与 §7 features 表合并解释 |
| 008 CEC/HKCU/卸载 | 维持+小修订 | 单实例锁统一；唤醒兜底并入 |
