# 架构重构方案 · 第 4 部分：迁移策略

## 4.1 分支策略（git 现状与单人现实）

**现状取证**：仓库当前只有 `main` 一个分支，远端 `gitee/main`；`docs/` 未跟踪（git status 显示 `?? docs/`）、README.md 已修改未提交；统一客户端脚手架 hermitix-htpc/ 与三个生产客户端是**兄弟目录**（备份/旧项目-20261127/hermitix-media/、备份/旧项目-20261127/hermitix-vision/、备份/旧项目-20261127/hermitix-lobby/），天然物理隔离。

**裁决：主干直接演进 + 里程碑 tag 回退点，否决长命 feature 分支。**

- 理由 1：单人 + AI agents，没有并行团队——长命分支只有合并成本（rebase/冲突/双份 CI）没有收益。
- 理由 2：融合工作全部发生在 hermitix-htpc/（独立目录），不触碰三个在役客户端目录——「主干演进」与「在役系统稳定」通过目录隔离达成，不靠分支隔离。
- 理由 3：vision 仍处 247 轮修复节奏（git log 近 10 条 7 条 vision），迁移期必须明确「bug 修在哪边」——**冻结规则**：某域的迁移 PR 合并前，其 bug 修复继续在旧仓库进行；该域在统一客户端中达成「功能对等 + 冒烟通过」并打 tag 后，旧仓库该域冻结，后续修复只进统一客户端。
- 落地动作：每个可回退里程碑打 tag（`v0.1.0-w0-skeleton`、`v0.1.0-w1-core-net`、`v0.1.0-w2-media`、`v0.1.0-w3-vision`、`v0.1.0-w4-lobby`、`v0.1.0-w5-release`）；docs/ 的提交与代码 tag 解耦（文档先行，代码后行）。

## 4.2 并行共存期设计（新旧并行，服务端不变）

- **协议不变是共存前提**：统一客户端的 net 层保持与旧客户端完全相同的线协议（统一信封 {code,data,message,traceId}——hermitix-htpc-server/README.md「响应信封 {code,message,data,traceId}」硬约束；media/vision 客户端已按此运行）。共存期不对服务端提任何「为新客户端而改」的需求。
- **端口隔离**：新旧单实例锁端口错开（ADR-001 修订【待确认 #3】），保证用户同时运行新旧客户端不互相误杀。
- **数据隔离**：新客户端只写 profiles/<name>/；首次启动从旧客户端导入（F5），旧客户端继续写自己的旧目录——双向不踩。
- **分发降级**：任何域迁移验收失败，统一客户端砍掉该 feature 发 minimal（ADR-007 + features 裁剪），该域用户继续用旧客户端——**这就是「单域阻塞不影响其它域发布」的运行时含义**。
- **共存终点**：三域全部 tag 验收 → 下线三个旧客户端的发布流水线（安装包保留归档），统一客户端接管家。

## 4.3 代码复用路径（core→net→cache→ui→settings 抽取顺序与依据）

> 顺序原则：**被依赖者先固化；每一步都可编译、可测、可单独 tag；先建门禁再搬代码**（否则耦合悄悄进场無人发现）。

| 步 | 交付 | 搬运/改造源（真实文件） | 验收 |
|---|---|---|---|
| S0 骨架 | workspace（hermitix-htpc/Cargo.toml 已备）+ app 空壳 + CI（check/test 矩阵）+ **xtask conflicts 脚本** | 无。先写「依赖图断言 R1~R6」再搬任何代码 | `cargo check --workspace`；`xtask conflicts` 空图通过 |
| S1 core | error（HermitErrorKind+code；**lobby HermitError 枚举 hermit-core/error.rs 591 行只做映射不搬枚举**）、constants（含 SERVICE_TYPE 待定值）、panic（取 vision/src/main.rs:22-46 版）、Profile（data_dir 回退链取 media/src/cache.rs:9-23）、ConfigStore（toml + watch<u32> + 版本迁移 + **旧客户端导入器 F5**）、lifecycle/registry | media/vision main.rs infra（~350 行） | core 单测 ≥70%；ProfileResolver 三实例并行目录隔离测试 |
| S2 net | ApiClient（信封解析取 media/src/api_client.rs:232-252 check_status/error_message；401 单飞续期取 vision/src/api_client.rs:109-152）、auth（vision refresh + media pair 流程 media/src/auth.rs:10-60 + login 合并）、discovery（**lobby/crates/hermit-client/src/discovery.rs 291 行整体移植 + 改 SERVICE_TYPE**，其 6 个单测随之搬入）、DomainLimiter、WsClient、DownloadEngine（现为空壳；素材取 lobby hermit-sync 的 downloader 1,469 行改造） | 约 1,300~1,600 行可搬/改 | mockito 信封/401/限流测试；discovery 冷启动零流量单测 |
| S3 cache | CachePool（r2d2，启动只开 meta.db，域库懒 ATTACH）、metadata（media cache.rs KV 直搬）、thumbnail（vision 缩略图 LRU 策略）、presign、SchemaMigrator | media/src/cache.rs 101 行 + vision thumbnail 逻辑 | 池并发获取/释放；schema 迁移单测 |
| S4 ui | theme（media/lobby/vision 三源合一 ~150 行，消灭 ~400 行重复）、UiShell/NavStack/ShortcutRouter/NotificationCenter/MediaSession、DesignSystem 组件（Button/Card/VirtualList/Toast/Modal——从 media/src/ui/library_page.rs、lobby games_page 抽取公共件） | theme ~400 + 组件抽取 | headless 编译；导航/快捷键冒烟 |
| S5 settings | Section 工厂 + 验证器 + 实验开关区 + 旧客户端偏好项迁移（lang/theme/keymap/server 历史） | **新写为主**——三个客户端均无独立设置体系，任务清单中「提取统一设置」应正名为「建设」 | 设置页 GTK 冒烟 + 持久化往返测试 |
| S6 域 | 见 4.4 | — | 每域独立 tag |

## 4.4 域迁移顺序与依赖

**顺序：media → vision → lobby → music/book 骨架。** 依据：

1. **media 先行**：最薄（4.5k）、链路最短（发现→登录→列表→mpv 播放）、Guard/播放会话模式已被架构设计.md 选为链路样板（链 2 即 media 播放）。价值：打通 app 壳 + 双域切换冒烟（W1 验收项），验证 Guard 时序。
2. **vision 第二**：6.4k，但 gui.rs 4,700 行是最大单体——按架构设计.md §2.6 的 vision 样板目录拆：timeline_page/viewer_page/slideshow_page 为表现层，timeline/viewer/annotation/slideshow 逻辑层纯化（无 gtk）。这也是「UI 拆分方法论」的试金石，跑通后 lobby 复用此法。
3. **lobby 第三**：12.8k + 三座大山——sqlx→rusqlite 重写（hermit-db 1,115 行）、std mpsc→UiMsg 重接、9 个内部 crate 拍平为 hermitix-lobby 单 crate 子模块（src/{api,types,cache,emulator,steam,sync,scanner}，crate 内子模块合法，不算 R1 违规）。hermit-emulator/steam/sync 逻辑层（4,148 行）可整块平移，主要成本在 DB 与 UI。
4. **music/book 收尾**：仅骨架（库列表+播放器/阅读器占位+DomainLifecycle），随 ADR-007 开关默认关、beta 可见。服务端插件未就绪前按 /api/discover capabilities 降级（契约 §2.1 已有该机制）。

## 4.5 回退点（每个域两道闸）

- **闸 1（搬运完）**：`cargo check/test --features <域>` 全绿 + `xtask conflicts` 零违规 → tag `v0.1.0-wN-<域>`。回退 = 删 tag 前的 workspace 代码，旧客户端分发不变。
- **闸 2（对等验收）**：与旧客户端功能对等冒烟（media：4K 播放/续播/转码；vision：时间线/查看器/批注/HEIC；lobby：扫描/启动/同步/冲突中心）+ 域切换压力 100 次 + 该域在旧仓库**冻结**。回退 = 恢复旧仓库该域发布，统一客户端砍该 feature 发 minimal。
- **全局兜底**：Plan B = 统一客户端始终保留 minimal（media+vision,45MB）形态，任何域失败都不阻塞其余域——这正是 ADR-007 + features 裁剪的架构价值，不是口号。

## 4.6 里程碑重排（对融合方案 §8「3 周 P0」的否决与替代）

| 周 | 交付 | 依据（单人+AI 实测产能口径） |
|---|---|---|
| W0 | S0 骨架 + S1 core + S2 net + S3 cache + S4 ui + S5 settings（共用层固化 + tag） | 5~7 天；大量代码可机械搬运（arch-01 §1.4） |
| W1 | media 域 + app 入口串起 + 双域切换冒烟（media/vision 未到时先 media+占位 vision） | 3 天；media 最薄 |
| W2 | vision 域（含 gui.rs 拆分） | 5~7 天；最大单体 |
| W3 | lobby 域前半（9 crate 拍平 + logic 层 + rusqlite 重写） | 4~5 天 |
| W4 | lobby 域后半（UI 重接 + 三域全量 CI 矩阵 + 统一搜索/通知） | 4~5 天 |
| W5 | music/book 骨架 + Profile 隔离验证 + 打包/签名/自动更新 + 文档 + 发布就绪 | 5 天 |

**结论：3 周否决；5 周目标 + 1 周缓冲（保守 6 周）。** 与 PM 的 PQ0 门禁冲突在容量而非设计——已在 arch-01 §1.5 向需求侧指出：P0 范围收敛为三域对等，music/book 进 beta 开关。
