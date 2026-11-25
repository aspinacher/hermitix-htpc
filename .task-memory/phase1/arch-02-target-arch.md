# 架构重构方案 · 第 2 部分：目标态架构

> 总体立场：**docs 方案资产基本健康，采纳其分层与治理框架；本文件逐条给出 采纳/修正/否决 + 理由**，不推翻重写。

---

## 2.1 架构总览（采纳 docs 分层，附 Mermaid 与模块表）

```mermaid
graph TD
    subgraph App 层
        APP[app<br/>main.rs 组装 <300 行]
    end
    subgraph 共用层
        CORE[hermitix-core<br/>Error/Config/Profile/Lifecycle/Guard/Panic/I18n/Constants]
        NET[hermitix-net<br/>ApiClient/Auth/Discovery/Limiter/Ws/Download]
        CACHE[hermitix-cache<br/>SQLite池/缩略图LRU/元数据/迁移]
        UI[hermitix-ui<br/>Theme/组件/UiShell/NavStack/Shortcut/通知/FullscreenGuard]
        SET[hermitix-settings<br/>Section工厂/验证器]
    end
    subgraph 域层（crate 间零依赖，经 cargo metadata 断言强制）
        MED[hermitix-media]
        VIS[hermitix-vision]
        MUS[hermitix-music]
        BOO[hermitix-book]
        LOB[hermitix-lobby]
    end
    APP --> CORE & NET & CACHE & UI
    UI --> CORE
    SET --> UI
    NET --> CORE
    CACHE --> CORE
    MED & VIS & MUS & BOO & LOB --> CORE
    MED & VIS & MUS & BOO & LOB --> NET
    MED & VIS & MUS & BOO & LOB --> CACHE
    MED & VIS & MUS & BOO & LOB --> UI
    MED & VIS & MUS & BOO & LOB --> SET
```

| 模块 | 职责 | 依赖 | 技术栈/来源 |
|---|---|---|---|
| app | 进程入口：Profile→单实例锁→panic→Config/Cache/Net→GTK Application→UiShell→首域激活→run | 全部 | tokio + clap；组装专用，>300 行即重构信号 |
| hermitix-core | 错误码体系、ConfigStore(toml+watch)、Profile、DomainLifecycle/Registry、Gpu/Audio/Io Guard、panic、i18n、constants | 仅第三方 | serde/toml/parking_lot/tracing；资产来源：media/vision main.rs、vision auth 之外的 infra |
| hermitix-net | 信封 ApiClient + 401 单飞续期、pair/账密/refresh、mDNS+TCP 发现、DomainLimiter 四队列、WsClient、DownloadEngine | core | reqwest 0.12 async + mdns-sd 3.0；资产来源：vision api_client、media auth、lobby discovery |
| hermitix-cache | CachePool(r2d2)+meta/thumbnail/metadata/预签名/SchemaMigrator；域库懒 ATTACH | core | rusqlite 0.29 bundled + r2d2 + r2d2_sqlite；资产来源：media cache + vision 缩略图策略 |
| hermitix-ui | Theme(三源合一)、DesignSystem 组件、UiShell/NavStack、ShortcutRouter、NotificationCenter、MediaSession、FullscreenGuard | core | gtk4 0.11 + libadwaita 0.7(仅系统明暗/设置窗) |
| hermitix-settings | Section 工厂 + 验证器 + 实验开关区 | core/ui | 新写（三客户端均无独立设置体系——迁移任务清单「提取统一设置」表述不实，应改为「建设」） |
| 5 个域 crate | 域业务：types/api/逻辑层/guards/background/ui 六段式 | core+net+cache+ui+settings | 由三个旧客户端拆分搬运 |

**核心链路**：
1. 启动：main → ProfileResolver::resolve(--profile/HERMIT_PROFILE) → SingleInstanceLock(47830+hash(profile)%1000) → install_panic_logger → ConfigStore::load(含旧客户端导入) → CachePool::open(仅 meta 库) → NetStack::new → gtk::Application::new(APP_ID) → UiShell::build(注册公共路由+各域路由表) → registry.activate(last_active) → Domain::init(同步壳) → app.run()。
2. 域切换：用户点 Tab → switching 防抖 → 旧域 shutdown(Drop Guards/abort_all/持久化) → 新域 init(注册路由/快捷键/起后台) → NavStack::push(域默认路由，先渲染壳+本地缓存快照，数据经 UiMsg 异步回灌) → ShortcutRouter/MediaSession 切换。
3. 播放：域 ui 层发 UiMsg → 域逻辑层 force_acquire(GPU/Audio) → ui 层 FullscreenGuard → api.get_play_url(信封,401→单飞续期→重试一次) → spawn mpv → tokio::spawn(心跳) → AbortHandle 存档。

## 2.2 对 docs 融合方案的逐条评审（采纳/修正/否决）

| # | 融合方案条目 | 裁决 | 理由与落地差异 |
|---|---|---|---|
| 1 | §1.1 资产盘点表 | **修正** | 代码规模列以实测替换（4.5k/6.4k/12.8k，合计 23.6k；hermitix-muse 排除维持）。文档 ~15k/~12k/~20k 高估约 2 倍，直接用于排期会造成容量误判 |
| 2 | §1.2 收益量化（含「复用 ~40%」） | **修正** | 「40%」限定为共用层内部复用率可信；客户端整体有效复用 ≈20~25%（arch-01 §1.4 给了逐项依据）。营销口径保留、排期口径必须换 |
| 3 | §1.3 七条硬指标 | **采纳+补口径** | 逐条落地与验证方法见 arch-06；补充：「单进程」指自家进程唯一——media 经 src/player.rs 外挂 mpv 是既定架构，播放子进程需在验收口径中豁免声明 |
| 4 | §2 仓库拓扑（11 成员+xtask） | **采纳** | 与 hermitix-htpc/Cargo.toml members 一致；xtask/conflicts.rs 是域间依赖强制检查的关键载体（cargo deny 管不了 workspace 内部 path 依赖，见 arch-06） |
| 5 | §3.1~3.4 crate 契约表 | **采纳+小修** | 小修：i18n「编译期键检查」改为 CI 键覆盖校验（两套真实实现都是运行时表）；FullscreenGuard 归属落到 ui（ADR-006）——注意架构设计.md §2.3 的 guard.rs 代码样例把它写进了 core::guard（持 gtk::ApplicationWindow），与 ADR-006 及代码结构.md §2.4 **自相矛盾**，按 ADR-006 改架构设计.md §2.3 样例 |
| 6 | §3.2 discovery `_hermitix-htpc._tcp.local.` | **修正** | 与实现现状三方不一致（media `_hermitix._tcp`、lobby `_hermitix-lobby._tcp`）；收敛为一个 core::constants::SERVICE_TYPE，取值以服务端实际发布为准【待确认 #1】 |
| 7 | §4 三类硬互斥 Guard | **修正** | `force_acquire`「5s 超时 panic」过激：单用户桌面应用，panic=用户重启。改为：try_acquire(500ms) → 广播请求 → 旧域 shutdown → 重试；5s 仍失败 → error 日志 + **降级**（如 4K 软解/非独占音频），不 panic。Drop 释放与非阻塞设计不变 |
| 8 | §5 三阶段启动编排 | **采纳+小修** | 小修：CachePool 启动时只开 meta.db，域库在域 init 时懒 ATTACH——否则「启动即 ATTACH 5 库」与 §1.3「首屏域<300ms / 冷启动<3s」自相矛盾；DomainInstance::init 必须是「同步壳（注册路由/快捷键）+ 异步数据装载」，否则域切换 500ms 不可达 |
| 9 | §6 多 Profile 物理隔离 | **采纳+小修** | tokens.json 落盘权限收紧（media 现把 access token 明文存 SQLite——cache.rs:54-75）；端口公式 47830+hash(profile)%1000 与 vision 实测基座吻合，但需避开旧客户端已占用段（迁移共存期新旧并行，见 arch-04） |
| 10 | §7 Feature Flag 矩阵（default=["media","vision"]） | **修正** | 与 ADR-007「四渠道编译 full + experiments 开关」双机制重叠。收敛为：minimal 渠道=features 裁剪（45MB 目标）；stable/beta/nightly=编译 full + config.experiments.* 控 music/book 可见性 |
| 11 | §8 迁移里程碑 3 周 P0 | **否决** | 单人+AI 产能下达不成（依据见 arch-04：共用层 5~7 天 + media 3 天 + vision 拆分 5~7 天 + lobby 7~10 天 + 其余 5 天 ≈ 4~6 周）。建议改为 5 周目标 + 1 周缓冲；「单域阻塞不影响其它域发布」的 features 隔离保留 |
| 12 | §9 风险控制清单 | **采纳+补 3 条** | 补：lobby 裸 JSON→信封的协议回退风险（见待确认 #2）；体积基线未实测（arch-06）；vision 修复主线冻结规则（arch-04） |
| 13 | §10 命名 / §11 质量内建 | **采纳+小修** | §11「单测覆盖率>80%」对迁移代码不现实：分层设槛——抽取的 core/net/cache/ui ≥70%（lobby discovery 自带 6 个单测可搬）、域逻辑层 ≥60%、UI 表现层以 headless 编译+导航冒烟为主；集成测试 100% 不降低 |

## 2.3 Guard 资源仲裁（目标态时序）

```
申请方(域逻辑层) → GpuExclusiveGuard::try_acquire(domain)      -- 非阻塞，500ms 内轮询
  ├─ Ok(guard RAII 令牌) ────────────────────────────────→ 持有
  └─ Err(occupied) → DomainEvent::ResourceContest{kind} 广播
                    → DomainRegistry::request_shutdown(holder, 500ms 宽限)
                    → 旧域 shutdown(Drop 释放) → 重试 try_acquire
                    → 5s 仍失败 → error + 降级路径（软解/共享音频），禁止 panic
```
- core::guard 持 Gpu/Audio/Io 三 Guard（**无 GTK 依赖**，R6 健康）；FullscreenGuard 因持 gtk::ApplicationWindow 归 hermitix-ui::guards::fullscreen（ADR-006）——同时仅一个活跃域，争用只发生在「放映/播放中强制切域」，压力测试覆盖。
- IoPriorityGuard：Windows SetThreadPriority / Linux ionice，Phase 2 空闲期任务统一套 `IoPriorityGuard::low()`。

## 2.4 四通道跨模块通信（采纳 ADR-005，含 lobby 改造说明）

| 通道 | 类型 | 用途 | 归属 |
|---|---|---|---|
| UiMsg | `async_channel::unbounded<UiMsg>`（每域一条） | 工作线程→GTK 主线程 | 域 crate |
| DomainEvent | `tokio::sync::broadcast<DomainEvent>` | LogoutRequired / ParentalTimeout / ThemeChanged 封闭三变体 | core::events |
| Config watch | `tokio::sync::watch<u32>` | 配置版本号 | core::config |
| WsClient 事件 | `tokio::sync::broadcast<ws::Event>` | 服务端推送 | net::ws |

- lobby 现状是 std mpsc/db_actor（arch-01 §1.2-8），迁移时把 UI 消息接到统一 UiMsg；**域 crate 内部**允许保留任何机制（db_actor 装在 hermitix-lobby 内合法，不跨 crate 即可）。

## 2.5 域懒加载与生命周期

- DomainRegistry：`factories: Map<DomainId, Fn(&Ctx)->Box<dyn DomainInstance>>` + `active: Option<Box<dyn DomainInstance>>`（**同时仅一个**）+ `switching: AtomicBool`（500ms 防抖，对应 constants::SWITCH_DEBOUNCE）。
- DomainLifecycle：`init(&Ctx) / shutdown() / shortcuts()`；init 只做同步注册，后台任务经 `AbortHandle` 全部存入域实例，shutdown 时 `abort_all()`（代码结构.md §7-5）。
- 域切换预算 500ms = 旧域 shutdown（毫秒级，abort+drop） + 新域 init 同步壳（<50ms） + NavStack push + 首屏从本地缓存渲染（网络刷新异步回灌）。

## 2.6 多 Profile 物理隔离（目标态目录）

```
%LOCALAPPDATA%\hermitix-htpc\
├── profiles/dad/{config.toml, cache/{media,vision,music,book,lobby}/, db/{meta.db,<域>.db...}, tokens.json(0600), panic.log}
├── profiles/kid/...
└── profiles/mom/...
```
- 一次写入点全部经 ProfileResolver 拼接，业务代码零 if；单实例端口 47830+hash(profile)%1000（kid/mom/dad 三实例并行可验）。
- 首次启动导入器（F5）：读旧客户端已知位置（media SQLite cfg.last_server/last_token、vision config.json、lobby theme.txt/hermit.db 的 server 行）写入新 Profile，老用户免重新登录。

## 2.7 启动编排（三阶段，含时间预算）

| 阶段 | 内容 | 预算 |
|---|---|---|
| Phase 0 | Profile/锁/panic hook；ConfigStore+meta.db+NetStack 并行 tokio::join；GTK Application+UiShell；首域 init(last_active) | 总 <3s（冷启动可交互） |
| Phase 1 | 用户切 Tab：旧域 shutdown→新域 init→导航 | 域切换 <500ms；首屏域 init <300ms |
| Phase 2 | BackgroundOrchestrator 30s 检查系统空闲，跑扫库/缩略图/刮削/索引/同步，IoPriorityGuard::low() + TokenBucket 限速 | 前台永不卡顿 |
