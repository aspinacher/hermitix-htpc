# 架构重构方案 · 第 7 部分：风险、依赖、待确认清单

## 7.1 待确认清单（架构开工前需要外部输入，不编造）

| # | 事项 | 影响 | 需要谁确认 |
|---|---|---|---|
| 1 | **mDNS 服务类型真实值三处不一致**：media `_hermitix._tcp.local.`（src/discovery.rs:17）、lobby `_hermitix-lobby._tcp.local.`（hermit-client/src/discovery.rs:14）、融合方案 §3.2/接口契约 `_hermitix-htpc._tcp.local.` —— 以 hermitix-htpc-server Discovery 插件实际发布值为准；取错=永远发现不了服务 | 阻塞 S2 net::discovery 常量定值 | 服务端负责人/查服务端源码 |
| 2 | **lobby 鉴权协议形状**：lobby AuthClient 期望裸 JSON `{user,tokenPair}`（hermit-client/src/lib.rs:159-179，error_for_status+直接 json），而服务端 README 硬约束统一信封 {code,data}（media/vision 均已按信封实现）——统一客户端的 /api/auth 系列（login/refresh/register/devices）到底是信封还是裸 JSON？若是信封，lobby 客户端 12 处裸解析需改造 | 阻塞 S2 net::auth 契约 | 服务端负责人 + lobby 联调 |
| 3 | **单实例锁端口基座最终值**：公式 47830+hash(profile)%1000 与旧客户端 47830(vision)/47831(media) 可能撞车（共存期并行运行）；建议基座迁到 47850 或开 【待确认】 | 并行共存期误判「已在运行」 | 我方定值，知会 PM |
| 4 | **full 五域体积基线**：唯一实测锚点是 lobby「debug 225MB→strip+thin LTO ≈<30MB」注释；五域全量+GTK+WIC crate 后能否 <70MB/<45MB 未测 | §1.3 硬指标 | S0 后第一周内实测（CI 基准） |
| 5 | **GTK4 进程 init 精确耗时**与冷启动 <3s 的关系 | 冷启动预算分配 | S0 后实测 |
| 6 | **media 域首屏数据策略**：媒体库无本地 items 表，冷缓存下首屏依赖网络——「首屏域<300ms」需明确指壳而非数据；是否给 media 加本地列表缓存 | 域切换体验 | 我方建议：壳 300ms 内、数据异步回灌；PM 确认口径 |
| 7 | **内存基线**（4K <800MB）无实测数据 | §11 门槛 | W1 后压力测试采样 |
| 8 | **ADR-001~004 原文缺失**：docs/决策记录 8 文件中 4 个错位重复、001~004 不存在（README 声称 001~008 独立文件）——001~004 涉及单实例锁/panic落盘/GTK 选型/存储选型，其结论已存在于代码与方案中但没有决策记录 | 追溯链断裂（audit_trace） | PM 侧补写或删改索引；不阻塞开工 |
| 9 | **music/book 服务端插件就绪时间**：「规划中」无排期——客户端按 capabilities 降级的策略若与服务端节奏不一致，会出现「已发布但 404」 | beta 渠道口碑 | PM + 服务端排期对齐 |
| 10 | **旧客户端冻结时点**：vision 仍处 247 轮修复节奏——迁移 PR 合并后 vision 的紧急 bug（安全级）是否回贴旧仓库 | 生产风险 | PM 裁定冻结规则细节 |

## 7.2 风险登记册（含缓解与兜底）

| 风险 | 概率 | 影响 | 缓解 | 兜底 |
|---|---|---|---|---|
| **域耦合回潮**（融合最大风险，§9 已有） | 高 | 阻断发布 | xtask conflicts 依赖图断言进 CI + PR 模板；S0 先建门禁再搬码 | revert + 拆共用 crate |
| **vision gui.rs（4,700 行）拆分超支** | 高 | W2 延期 | 按架构设计.md §2.6 样板目录拆；纯逻辑层优先（可单测），表现层逐页搬；每页独立 PR | 拆到「壳+主流程」先对等，次要页面后续迭代 |
| **lobby sqlx→rusqlite 重写引入查询语义差** | 中 | 游戏库数据读错 | SQL 文本 90% 平移 + hermit-db 自带 5 个测试文件（games_ui_test/steam_items_test/tags_test 等）先行搬运作为安全网 | 该域回退闸 1（旧客户端继续分发） |
| **lobby 协议形状回退**（裸 JSON vs 信封，待确认 #2） | 中 | 登录/同步失效 | 迁移前联调验证；net 层信封解析加「裸 JSON 兼容探测」开关（仅 lobby 域启用，过渡后删） | 开关关闭即回到旧行为 |
| **体积超标** | 中 | 指标不达 | 依赖净删除 3 项 + minimal features 裁剪 + release-lto fat LTO | minimal 渠道（media+vision,45MB）兜底 |
| **Guard 死锁** | 中 | 崩溃/卡死 | try_acquire 非阻塞 + 500ms 宽限 + 降级路径（禁 panic，修正 §4「5s panic」）；并发抢占单测 | panic hook 上报 → 重启自动恢复 |
| **配置迁移失败/老用户需重新登录** | 中 | 口碑 | ConfigStore 版本号 + 自动迁移 + 从旧客户端导入（F5）+ 单测 v1→v4 | 备份旧配置+重置默认+上报 |
| **并行共存期新旧实例互杀** | 中 | 用户困惑 | 端口错开（待确认 #3） | 第二实例唤醒兜底（lobby FindWindowW 思路并入） |
| **单人产能与 3 周 P0 冲突** | 高（已发生） | 质量失守 | 5 周+1 周缓冲重排（arch-04 §4.6）；P0 范围收敛为三域对等 | music/book 进 beta 开关（ADR-007 已留） |
| **旧客户端在役期双写混乱** | 中 | 修错地方 | 冻结规则（迁移 tag 后旧仓冻结） | 紧急安全修复双贴流程（待确认 #10） |

## 7.3 对团队成员的依赖

- **scenario-product-manager（需求范围）**：①实测规模表（arch-01 §1.1）回写 docs  §1.1；②P0 范围与排期冲突按 arch-04 §4.6 对齐；③音乐/书籍领域 capabilities 降级口径（待确认 #9）；④ADR-001~004 补写（待确认 #8）。
- **服务端（hermitix-htpc-server，非本团队成员但强依赖）**：待确认 #1（服务类型）、#2（信封 vs 裸 JSON）。迁移期要求：**服务端协议冻结不变**，共存期唯一前提。
- **team-lead**：本文件即架构侧完整交卷；后续如需把 xtask conflicts 脚本规格展开为实施任务卡，可在 W0 排期内追加。

## 7.4 演进路径（架构长期信号）

| 触发条件 | 演进动作 | 成本估计 |
|---|---|---|
| 五域全部对等 + tag | 冻结三个旧仓库发布；统一客户端接管家；删三个仓库存档分支 | 1 人日 |
| music/book 服务端就绪 | 翻 experiments 开关转正；补全两个域逻辑层 | 按域 3~5 人日/域 |
| 域数量 >5 或多渠道分叉严重 | 域内插件化（dlopen 动态域）——**当前不建议**：单人运维 + 签名/兼容矩阵成本远超收益，workspace features 已够 | 不实施 |
| 单用户媒体库 >10 万项 / 缩略图磁盘超配额 | ThumbnailCache 配额告警 + 本地搜索索引（SQLite FTS5） | 3~5 人日 |
| 服务端 WS 事件量上涨 | WsClient 按域订阅过滤 + 背压 | 2 人日 |
