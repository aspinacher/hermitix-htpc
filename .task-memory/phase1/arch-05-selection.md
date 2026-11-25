# 架构重构方案 · 第 5 部分：技术选型裁决表

> 版本约束基准：hermitix-htpc/Cargo.toml（workspace.dependencies 已锁：gtk4 0.11 v4_12 / libadwaita 0.7 v1_5 / reqwest 0.12 blocking+json+rustls / tokio 1 / rusqlite 0.29 bundled / r2d2 0.8 / r2d2_sqlite 0.23 / mdns-sd 3.0 / async-std 1.13 / serde/tracing/chrono/uuid/dirs/clap/toml/notify/parking_lot/once_cell/futures；profile.release strip+thin LTO+O2+cgu1+panic=abort，另备 release-lto fat LTO+O3）。

---

## 5.1 主裁决表

| 领域 | 主选方案 | 备选（被否决） | 否决理由 | 适用前提 |
|---|---|---|---|---|
| GUI 框架 | **GTK4 0.11 + libadwaita 0.7（保持）** | Iced 0.13 / Tauri 2 / slint | Iced：23.6k 行 GTK 资产全部作废，单人维护两套 UI 范式，丢失 gvsbuild/MSYS2 GTK 运行时分发与既有排障经验；Tauri：WebView 运行时体积/安全面/打包链全部重建，现有 Rust+GTK 前端推倒重来；slint：生态最小、无 GTK 集成资产、游戏领域（lobby）所需的平台嵌入能力最弱 | 服务端 D-5 已钦定 Rust+GTK4（docs/03-架构方案.md）；三客户端已验证；团队成员唯一 |
| GUI 组件范式 | **GTK4 基座 + adw 仅用于系统明暗绑定与设置窗 + media CSS 皮肤全域** | 全面 libadwaita 化重写 media/vision | media 纯 GTK 自绘 CSS 已生产打磨（theme.rs 三源同构）、lobby 已是 adw——重写两个已上线界面 = 零业务收益 + 全量回归；adw 组件与 media 皮肤 Palette 混用会双轨制 | 组件提升遵守 ADR-006「第二个域需要才提升」 |
| 本地存储 | **rusqlite 0.29(bundled) + r2d2 0.8 + r2d2_sqlite 0.23** | sled / redb / sqlx 全栈统一 | sled/redb：无 SQL 检索能力，三客户端全部查询依赖 SQL（媒体库/时间线/游戏库），重写查询层代价远超收益；sqlx 统一：编译期宏检查对单人无净收益（离线元数据 dataset、query 缓存增加构建复杂度），且 hermit-db 1,115 行 SQL 约 90% 可平移至 rusqlite——坚持 Cargo.toml 已锁主线，lobby 迁移时 sqlx 整体移除 | bundled 消除系统 SQLite 分发，利好 MSI 单人打包；SQL 平移属机械工作 |
| 网络层 | **统一 async：tokio + reqwest 0.12 async 主线；blocking 特性仅保留给 headless CLI 与 lobby 既有 actor 线程（spawn_blocking 隔离）** | ①全量 blocking ②再引 async-std stack | ①lobby 现状是 blocking——UI 线程 schema 阻塞风险，与「前台永不卡顿」硬指标直接矛盾（lobby main.rs 内联大量阻塞调用）；②media discovery 用 async-std block_on 驱动 mdns crate 是历史包袱——换 mdns-sd 同步 receiver（lobby discovery 已用）后 async-std 依赖可整个消失，纯瘦身而非新增 | reqwest 0.11→0.12 升级仅影响 media/vision（语义兼容，CI 验证） |
| 服务发现 | **mdns-sd 3.0（Cargo.toml 已锁）+ 以 lobby discovery.rs 291 行为基底移植** | mdns 3.0（media 现状） | mdns crate 绑 async-std（被迫多背一个异步运行时）、单服务类型硬编码、无 TCP 兜底、无测试；lobby 版有 /healthz 子网扫描兜底 + 30s 缓存/5s 冷却防风暴 + 6 个单测 | 服务类型常量取值【待确认 #1】 |
| 进程/仓库模型 | **单 workspace 单可执行 + 域 crate 内部子模块化** | 把 lobby 9 crate 作为 workspace 外部成员平移 | 外部成员依赖白名单（R1/R2）随即失效——hermit-client→hermit-core→hermit-db 的路径依赖会间接触碰域的「只准依赖 core/net/cache/ui/settings」规则；拍平为 crate 内 src/ 子模块合法且消除该风险 | hermit-sync 的 actor 线程保留 blocking 调用合法（非 GTK 主线程） |
| 凭据存储 | **tokens.json 0600 + Windows DPAPI 加密（Phase 2 增强）** | 维持明文 SQLite KV（media 现状） | token 明文落盘是多 Profile 家庭场景的实质风险（kid/dad/mom 同机）；DPAPI 加密零权限零依赖，仅 Phase 2 —— P0 至少权限收紧 | 迁移导入器负责从旧位置读取并改写 |

## 5.2 各裁决的现状依据摘要

- GTK4：media/Cargo.toml:13 与 vision/Cargo.toml:12 均为 `gtk4 0.11 v4_12`；lobby/apps/desktop/Cargo.toml:8-9 为 `gtk {0.9, package="gtk4"}` + `libadwaita 0.7`——版本号差异（0.9 vs 0.11）是命名/补丁位差异，统一到 workspace 的 0.11 即可，**无代码破坏**（同一 crate 的 rename）。
- rusqlite：media/Cargo.toml:25 `rusqlite 0.29 bundled` 生产验证；lobby/workspace Cargo.toml:20 `sqlx 0.8 sqlite` 是唯一分歧点，已在 ADR-004 裁决重写。
- reqwest：三个现状分别是 0.11 async ×2 + 0.12 blocking ×1，workspace 统一 0.12 后 blocking feature 全仓库保留但仅在隔离线程使用。
- 打包：单 MSI（WiX）+ AppInstaller 自动更新 + EV 签名维持（融合方案 §7/发布流程既定）；被否备选：便携 ZIP 优先——自动更新/签名/渠道管理全要重建，且多 Profile 的 %LOCALAPPDATA% 布局在便携模式下更难保证一致。

## 5.3 依赖健康度（目标态准出清单）

-  可消除依赖（净删除）：async-std（换 mdns-sd 后）、sqlx（lobby 重写后）、mdns（media discovery 替换后）——三处净删除。
- 新增：无（全部依赖均已在 hermitix-htpc/Cargo.toml 锁定）。
- `cargo deny check` 保留用于外部依赖 license/security/sources 审计；workspace 内部域间依赖强制改用 xtask conflicts（cargo metadata 图断言，见 arch-06）。
