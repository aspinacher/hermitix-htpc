# 学习领域 · 卷 5（L6-L10）

> 母册：领域模型与契约缺口.md（卷 1）。

## L6. gap 编号清单（LEARN-G01~G20）

> 每条四列：功能点需要 / 服务端现状（带 file:line 证据）/ 降级路径（对接 04 §1.5）/ 处置建议。P0=阻塞 Must 功能点；P1=阻塞 Should；P2=优化。

| 编号 | 功能点需要 | 服务端现状（证据） | 降级路径 | 处置建议 | P |
|---|---|---|---|---|---|
| LEARN-G01 | 卡片挂媒体（图文卡/音频卡） | `learn_card` 仅 front/back 文本；`createCard` 只读 front/back（`LearnEndpoints.java:110-113`） | v1 卡片纯文本；媒体走 LRN-E04 LessonResource / LRN-E21 CardDeckLink，卡详情只做 markdown 子集渲染 | 本次不做卡片媒体字段；课时资源引用承载媒体 | P2 |
| LEARN-G02 | 家庭共享卡组 | 全部表按 `user_id` 硬隔离（`learn_deck.user_id`、`DeckMapper.listByUser`）；无成员/共享实体 | v1 卡组仅私有；共享走 §L5.3 `learn_deck_member` + share_code | 新增 deck_member 表 + 5 条成员路由；共享复习进度成员独立【待 PM 终裁】 | P1 |
| LEARN-G03 | 卡片/卡组列表分页 | `listCards`/`listByDeck` **无 limit/offset**（`CardMapper.xml` listByDeck 全量）；decks 列表同样全量 | 客户端本地分页 + 虚拟列表；千卡以上首屏卡顿 | 增 `limit/offset` 与 `q`；响应统一 `{items,limit,offset}` | P1 |
| LEARN-G04 | 复习队列可控上限 | `int limit = 50` 硬编码（`LearnEndpoints.java:153`） | 客户端按 50 分批 + `before/after` 本地翻页 | 增 `limit`(clamp 1..200)+`deck_id?`+`include_new?` | P0 |
| LEARN-G05 | 统计窗口可选 | `int days = 7` 硬编码（`LearnEndpoints.java:196`） | 客户端展示 7 日窗口；更长周期本地聚合 review_log | 增 `days`(clamp 1..365) | P1 |
| LEARN-G06 | 课程/章节/课时实体 | **完全不存在**（V1 仅 3 表，无 course/chapter/lesson） | 无降级路径（LMS 主体） | §L5.1 课程组 13 条路由 + §L5.2 4 张表 | **P0** |
| LEARN-G07 | 报名/学习进度 | 无 enrollment / lesson_progress 表 | 本地 progress_percent 仅供展示，无跨设备 | §L5.1 报名组 5 条路由 + 2 张表；progress 进同步白名单 | **P0** |
| LEARN-G08 | 作业/提交 | 无 assignment / submission 表 | 无降级路径 | §L5.1 作业组 5 条路由 + 2 张表 | **P0** |
| LEARN-G09 | 考试/题目/尝试/成绩 | 无 exam / question / attempt / answer 表 | 无降级路径 | §L5.1 考试组 9 条路由 + 4 张表 | **P0** |
| LEARN-G10 | LWW 仲裁字段 | 既有表**无 updated_at/rev/deleted_at**（V1 schema 仅 created_at） | 客户端以本地 updated_at 自管时间戳；服务端不返回则视为「服务端值恒旧」→ 本地恒赢（**危险**：服务端教师批改会被本地覆盖） | ALTER 补 rev/updated_at/deleted_at + 写路由返回；PUT 支持 If-Match | **P0** |
| LEARN-G11 | learn 实体进同步白名单 | sync pull/push 实体名单为服务端注册表，learn 实体未注册（04 §3.4） | v1 learn 全量直连 HTTP，不进 outbox；断网只读本地缓存 | sync 实体注册 + 批量上报 `/api/learn/review/report` | **P0** |
| LEARN-G12 | 时间语义一致 | 服务端全用 `LocalDateTime.now()`（`LearnEndpoints.java:74/122/154/179/197`），`due_at` 无时区；响应 `s.dueAt().toString()`（:188）本地时间串 | 客户端按「服务端时区=服务端部署时区」假设 + `server_now=true` 校准；差异 >5min 提示 | 时间字段统一 RFC3339 带时区；review 响应带 server_now | **P0** |
| LEARN-G13 | 评级幂等 + 客户端权威 | `grade` 无 batch_id/幂等键，每次调用即 INSERT 一条 review_log 并 UPDATE card（`LearnEndpoints.java:170-182`）；SM-2 在服务端算（:174） | 客户端本地评级不入队即生效（离线缓存排期）；联网后按 batch_id 去重上报 | §L3.3 v1.1 排期口径 + report 批量路由 + 对账字段 | **P0** |
| LEARN-G14 | 统计多维度 | `dailyStats` 仅 (day, reviews, correct) 三列（`ReviewLogMapper.xml`） | 客户端本地聚合 per-deck/per-card；保留率/新卡数本地算 | 增 scope/deck_id/retention 参数 + total/retention/new 字段 | P1 |
| LEARN-G15 | 复习队列按卡组过滤 | `dueQueue(userId, now, limit)` 无 deck_id 维度（`CardMapper.xml`） | 客户端拉全量后本地按卡组过滤（50 上限下可行） | 增 deck_id 参数 + 索引 | P1 |
| LEARN-G16 | **归属校验（安全高危）** | `requireDeck`/`requireCard` 仅 findById **不校验 user_id**（`LearnEndpoints.java:206-216`）；`listCards` 连 requireDeck 都没有（:98-102）；`grade` 的 findById 同样不校验（:170） | 无客户端可兜底的降级路径（服务端必须修） | **LEARN 插件最高优先级安全修复**：所有按 id 路由加归属/成员校验，越权回 403 | **P0** |
| LEARN-G17 | 服务端账号 ↔ 本地 Profile 映射 | 服务端无 Profile 概念（user_id 一维） | 客户端本地映射表；一个服务端账号可多 Profile，一 Profile 一账号 | 客户端 `learn_profile_map` 持久化；服务端无需改 | P1 |
| LEARN-G18 | 家长控制横切 | learn 无 grade_level/allowed_domains 概念 | v1 learn 仅在 kid Profile 隐藏侧栏（粗粒度） | course.grade_level + COM-12 钩子接线；M 期版本交付 | P1 |
| LEARN-G19 | 对账可观测 | review_log 无 prev_/next_ 调度快照、无 elapsed_ms | 客户端对账只能比对服务端返回的 final 值，无法回溯推导 | ALTER 补 prev_/next_ 快照列；差异率监控 | P1 |
| LEARN-G20 | H2 兼容 | `dailyStats` 用 `DATE_SUB(CURDATE(), INTERVAL n DAY)`（MySQL 方言；`ReviewLogMapper.xml`） | 客户端不使用该端点做唯一统计源（本地聚合兜底） | 后端确认 H2 兼容写法或方言分支 | P2 |

**gap 汇总**：P0 阻塞 Must 的 **9 条**（G04/G06/G07/G08/G09/G10/G11/G12/G13/G16 计 10 项，其中 G16 安全最高优）、P1 6 条、P2 2 条。**v1（M 期）可交付范围**：记忆卡 CRUD + 复习队列 + 评级 + 本地统计（承接既有 11 条的 verified 部分 + 客户端本地兜底）；**M+1** 交付 LMS 主体（G06~G09）。

---

## L7. 与六域边界（learn 只承载学习工作流，不沉淀媒体资产）

| 域 | 提供给 learn | learn 回给的 | 边界红线 |
|---|---|---|---|
| **office**（文档块中枢） | 文档块 id 作为 `LessonResource.resource_domain=office` 的 `resource_ref`；块内容与版本由 office 管 | 课时结构（lesson 树）作为「学习路径」反向引用块 | learn 不复制块内容、不做第二套块版本；块 id 命名规范【待确认：office 域归属与块 ID 格式】 |
| **book** | `book_id` 作为课时 reading 资源 | 阅读进度经 book 自己的 `PUT /api/books/{id}/progress` 回流，learn 只读 `LessonProgress.position_str` 做展示 | learn 不写 book 进度（单写者原则）；跨域写必须经目标域自己的门面 |
| **media** | `media_id` 作为课时 video 资源；播放器复用 media 播放器 | 播放进度由 media 心跳上报，learn 不参与 | learn 不实现视频播放/解码 |
| **music** | `track_id` 作为课时 audio 资源 | 无 | learn 不做音频渲染 |
| **vision** | `photo_id` 作为课时 reading/reference 资源（图文课） | 无 | learn 不做图片渲染 |
| **lobby** | （可选）课程可关联模拟器教学包 | 无 | v1 不做 |
| **learn 自身** | 卡组/课程/作业/考试 | — | learn 唯一自有资产 = 学习结构 + 卡组 + 提交/成绩 |

**跨域跳转机制**：`LessonResource` → `(DomainId, RouteId)` → 进程内 `NavStack`（02 §2.2）；目标域未加载则先 `DomainLifecycle::load`；目标域 feature 未编译进当前渠道（如 standard 无 book）→ shim 返回 `Unsupported{Domain}`，课时显示「此内容在本渠道不可用」而非崩溃。
**跨域数据流**：只走 02 §2.3 三通道（HomeCard / Notification / DomainEvent）；learn 的「继续学习」卡片经 `continue_items(limit)` 进 COM-11，`search_items` 进 COM-04。

---

## L8. 对 02 架构的修订（第七域引入的连锁修订）

| # | 修订旧料（02 原文） | 修订后 | 理由 | 代价/动作 |
|---|---|---|---|---|
| 1 | 02 §2.4：每 Profile **6 个 SQLite 文件**（meta.db + media/vision/music/book/lobby.db） | **7 个文件**（+ learn.db）；启动仍只开 meta.db，learn.db 随域 `load` 懒 ATTACH | 第七域的物理隔离必须遵循同一定律；6 文件是五域时代的定值 | 03 数据模型详设 §追加 learn 库（本文件 §L3.2 表清单为底稿）；QA 的「三 Profile 并行零串扰」断言基线从 6 文件改 7 |
| 2 | 02 §2.3 模块表：**10 crate + app** | **11 个业务域 crate + app**（+ `hermitix-learn`） | 域插件模型不变，新增一个插件即可 | 根 Cargo.toml members + features 增 `learn`；xtask conflicts R1/R2 白名单增 learn；CI 矩阵增 `learn` 单域测试 |
| 3 | 02 §4.6 / 04 §4.6：可冲突实体白名单**三类**（播放进度/阅读进度/照片元数据） | **六类**：+ lesson_progress、card、deck（学习域三类）；新增实体类型须 ADR（原条款保留） | LMS 的进度与调制度天然双端可写 | 写 ADR-012（学习域同步白名单扩容）；outbox 与 sync_state.meta.db 分区增 `scope='learn'` |
| 4 | 02 §3.1 #21 渠道常量表：minimal / standard / full / headless | 增口径：**standard 不含 learn**（LMS 属 beta/full 能力） | learn = 新域 + 服务端需大幅扩展，首发 stable 不承载 | build.rs CHANNEL 常量表注释更新；learn 在 full 渠道默认经 experiments 开启 |
| 5 | 02 §1 NFR（112 功能点底盘） | **+LRN 族功能点**（18 项，见 §L9） | 第七域必须有功能点簿记才可排期 | 01-需求与功能点详设 §追加 LRN 表；MoSCoW 与 M 期排期待 PM 裁定 |

**无修订项（确认不变）**：DomainLifecycle 协议、三层 Guard、401 单飞、`net::download` 唯一实现、双信封、三 Profile 端口/目录/token 三层隔离、compat shim 降级矩阵——learn 全量复用，无架构新机制。

## L9. LRN 功能点簿记（18 项，供 PM 接入 MoSCoW）

| 编号 | 名称 | 依赖服务端 gap | 建议 MoSCoW |
|---|---|---|---|
| LRN-01 | 课程库浏览（我的课程/家庭共享） | G06 | Must |
| LRN-02 | 课程/章节/课时树编辑 | G06 | Must |
| LRN-03 | 课时学习（资源引用 + 跨域跳转） | G06/G17 | Must |
| LRN-04 | 报名与课程进度 | G07 | Must |
| LRN-05 | 作业与提交 | G08 | Should |
| LRN-06 | 考试与答题 | G09 | Should |
| LRN-07 | 成绩与批改 | G08/G09 | Should |
| LRN-08 | 记忆卡库（卡组/卡片 CRUD） | G03（既有 11 条承接） | Must |
| LRN-09 | 复习队列与评级 | G04/G15 | Must |
| LRN-10 | 离线评级与对账 | G11/G12/G13 | Must |
| LRN-11 | 卡组共享（家庭共建） | G02 | Should |
| LRN-12 | 学习统计 | G05/G14 | Should |
| LRN-13 | 继续学习卡（COM-11 聚合） | 无（本地即可） | Must |
| LRN-14 | 课程/卡片搜索（COM-04） | 无（本地即可） | Should |
| LRN-15 | 家长控制横切投影（COM-12） | G18 | Should |
| LRN-16 | learn.db 数据自愈（COM-15 投影） | 无（hermit-db 单一实现） | Should |
| LRN-17 | 课时资源跨域解析与降级 | G06 | Should |
| LRN-18 | 课程发布/归档状态管理 | G06 | Could |

## L10. 待确认清单（交 PM / 后端终裁）

1. **LEARN-G16 归属校验**：越权改写/删除/读取他人卡组与卡片——learn 插件最高优先级安全修复，建议列为服务端 SEV-1，须在后端任务书显式立项（非「优化建议」）。
2. **LEARN-G12 时间语义**：`LocalDateTime` → RFC3339 带时区的服务端改造范围（含既有 review/stats 响应），以及客户端 `server_now` 校准的容差阈值。
3. **共享卡组复习进度**：方案 A（调度态按成员分列）或方案 B（viewer 本地 fork）——影响 `learn_card` 是否需拆 `card_progress` 表。
4. **LEARN-G11 实体名单**：learn 实体的 sync 注册名（`learn_course` / `learn_card` …）与单复数形裁定，避免重蹈 04 §3.4 S1「unknown entity」。
5. **LEARN-G20 H2 方言**：`DATE_SUB(CURDATE(), INTERVAL n DAY)` 在 H2 测试库是否可用，决定 stats 查询是否需方言分支。
6. **office 域归属与块 ID 命名规范**：`LessonResource.resource_domain=office` 的前置依赖，未定义前 v1 只支持 media/vision/music/book/learn/external 六种域。
7. **M 期排期**：LRN 族 18 项的 MoSCoW 与里程碑归属（v1 记忆卡 vs M+1 LMS 主体的切分点）须由 PM 与总体方案对齐，本文只提供拓扑依赖（G06~G09 是 LMS 主体的硬前置）。
8. **考试双时钟仲裁**：客户端到期锁定与服务端 `close_at` 不一致时的口径（建议服务端 closed 优先 + 客户端 5s 宽容）。

---

> **衔接**：本文是学习域 Phase 1 架构权威；`契约盘点.md` + `基线快照-v1.json`（11 条既有 + §L5.1 新路由）由后端工程师按 04 §1.6 生产；learn.db 表结构定稿交数据建模工程师（03 追加）；功能点 MoSCoW 与排期交 PM（01 追加）；测试用例（含 SM-2 金样测试、离线评级队列、弱网对账）交 QA。

