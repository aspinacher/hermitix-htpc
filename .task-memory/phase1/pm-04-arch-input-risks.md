# pm-04 给架构师的输入 + 风险与待确认清单

## 1. 域边界建议（供梁承宇裁决，带理由）

- **沿用 docs 拓扑**：5 域 crate（media/vision/music/book/lobby）+ 5 共用 crate（core/net/cache/ui/settings）+ 极薄 app（<200 行）。域间零依赖由 cargo deny 强制（融合方案 §1.3）。
- **hermitix-lobby 迁入必须先拆分**：现状 9 个 hermit-* crate。建议 hermit-scanner/steam/emulator/metadata 归并入 hermitix-lobby 域内部子模块；hermit-core/client/db 与 hermitix-core/net/cache「去重合并」；**hermit-sync 的下载引擎与 hermitix-net::download(CORE-03 任务卡) 重复，二选一，勿双实现**。
- **横切能力一律上收共用层**：家长控制过滤钩子（COM-12）、通知（COM-05）、首页卡片 DTO（COM-11）、下载引擎（流程U）、解说同步算法（CaptionSync）必须是共用层能力，禁止每域重写。
- **边界红线**：域 Crate 不得依赖其它域；跨域只走四通道（ADR-005）；媒体库路径/转码档位/刮削源等「服务端资产」由服务端 web-console 管理，客户端只读+跳转（需求走查分类修正 2）。

## 2. 域间依赖清单（按 MUST 交付顺序）

| 依赖方 | 被依赖方 | 契约 | 出处 |
|---|---|---|---|
| COM-11 首页 | 全部 5 域 | DomainLifecycle::continue_items(limit) -> Vec<HomeCard>（只读钩子） | 功能协作 交接点 5.5 |
| COM-12 家长控制 | 全部 5 域 | 各域查询层过滤钩子 + 播放前校验 + UiShell 前台活跃计时 | COM-12 详情卡 |
| COM-03 设置 | 全部 5 域 | 各域 Section 工厂（signature 带域 Config） | 界面交互 §3.4、UNI-01 |
| COM-04 搜索 | 全部 5 域 | 各域 search_items 数据源 | UNI-02/04 |
| COM-05 通知 | 全部 5 域 | 转码/扫描/下载/游戏退出事件订阅 | UNI-03/04 |
| COM-14 屏保 | VIS-16 放映引擎 | 复用 SlideshowController + 全屏接管 | COM-13-14 任务卡 |
| VIS-37/MED-18 音频氛围 | MUS 引擎 + Guard | 共享/独占仲裁 + duck | 功能共存 §2/§3 |
| MED-22/BOO-25 下载 | hermitix-net::download | DownloadEngine（分片/断点/限速/暂停） | 流程U、CORE-03 |
| VIS-16 解说 | hermitix-net 批注查询 | description→整图批注→无 三级降级 | 交接点 3 |
| 服务端发现 | htpc-server discovery-plugin | mDNS 服务类型统一 | 见风险 R1 |

## 3. 必须保留的 docs 资产（复用，勿重写）

| 资产 | 理由 |
|---|---|
| 业务流程 A~W 23 个（audit_trace.py flows_found=23 实查） | 逐步规格可编码；F/G/H/I/J/K/L/W 与已实现客户端对应 |
| VIS-16 详情卡 + 流程W + 界面交互 §2.4a + 接口契约 2.3a/2.3b | 全库唯一达到可执行深度的功能点族；放映是家庭场景差异点 |
| 接口契约 §1（信封/错误码/限流/认证）+ §3 预签名 URL + §4 版本兼容 + §5 限流配额 | 与实现一致的横切规范 |
| 功能共存（Guard 判定表 + 数据冲突策略）+ 功能协作（交接点 1~6/5.5） | 互斥与交接是全库最难重写的部分 |
| ADR-005（四通道）/006（FullscreenGuard 归属）/007（渠道可见性开关）/008（CEC/自启/卸载保留） | 与现有三客户端实践一致 |
| 80 张任务卡的结构（输入/产出/验收命令/通过标准/依赖） | 可被 AI 代理独立消费的模板（执行计划粒度为 0.5~2 人日） |
| 需求走查 R1~R10.5 + 12 条业界对照判定 | 取舍依据（ niche：排除外网分享/社交） |
| 组件库（设计令牌/字号阶梯/font_scale 四旋钮） | 三客户端主题系统已是先例 |
| lobby 的 contracts/openapi.json + server contracts/{media,lobby}-contract-baseline.txt | 契约基线化的现成起点 |

## 4. 可废弃重写 / 必须修正的部分（附理由）

| 部分 | 处置 | 理由 |
|---|---|---|
| 接口契约 §2 各域端点清单（54 个） | **重写为「服务端实测基线」** | 系统性不符：media 实为 /api/media、/api/playback/record|history、/api/transcode；book 实为 /api/books/*（文档写 /api/book/items/*）；music 实为 /api/music/tracks|favorites|track/{id}/stream（文档的 lyrics 端点不存在）；文档的 /api/vision/photos/{id} 复数形态服务端为 /api/vision/photo/{id} |
| 功能点索引 §1 文档结构段、§3 优先级矩阵、各域一览「功能点数」字段 | 修正 | §1 写 COM×12/MED×19/VIS×18/MUS×15/BOO×14/LOB×14（=92）与实际 107 不符；§3 矩阵 46/42/19 应为 48/44/15；COM 一览写 14 实列 15、MED 一览写 22 实列 23 |
| 融合方案 §1.1 现状盘点 + §8「3 周 P0」里程碑 | 修正 | music-plugin(1449 行)/book-plugin(903 行)/learn-plugin(808 行) 已存在，非「规划中」；3 周计划与单人+AI 现实不符（见 pm-02） |
| README 计数（151 篇 vs 实 152 篇 md / 157 文件） | 修正 | 以 check_docs.py 输出（扫描 152、功能点卡 107）为准 |
| 架构设计 §3.3（music/book/lobby 域接口只有一句话「同模式」） | 重写补齐 | 三域契约缺失=开发不可执行（S1） |
| 架构设计 §13.1 WASM 插件域 | 标注 Won't | 无生态需求 |
| ADR 三个文件 H1 标题错标 | 修正 | 域懒加载与生命周期.md、多Profile物理隔离.md、融合方案.md 的 H1 分别误植 ADR-008/ADR-007/ADR-005 标题；ADR-001~004 未编号 |
| 终审材料包 | 归档+重出 | 声称「P0~P4 全过 / 144 文档 / API 53 / P2 backlog 6」与实测（152 md、api_defined=54、P2=15、P1 门当前 FAIL）不符；docs 未入 git、无冻结 tag |
| 执行计划排期错位 | 修正 | COM-11（P0）排到 W3-D5；VIS-33 人脸识别仅映射到 VISION-08 分类模块；MED-27 映射合理但 VIS-16 之外的放映相关任务缺少服务端 captions 前置说明 |
| check_docs.py 规则集 | 扩展 | 增 R-count 矩阵行合计校验、R-api-server（契约 vs 服务端）、R-pri（P0/P1/P2 与 MoSCoW 双轨） |

## 5. 风险四列表

| 风险 | 等级 | 影响 | 缓解 | 兜底 |
|---|---|---|---|---|
| docs 未入 git（git ls-files docs=0）、无基线 tag、P5 未签 | S1 | 157 文件无版本保护；改动不可追溯 | M0 立即入库 + tag docs-v1.1-frozen | 冻结后走 ADR/问题单变更控制 |
| API 契约与服务端系统性不符（54 vs 实测） | S1 | 按错误契约开发=大面积返工；music/book 直接不可用 | M1 起每域交付前产出契约基线 diff；新增 R-api-server 门禁 | 以服务端为准重建 §2 |
| mDNS 三套服务类型并存 | S1 | COM-02 发现功能不可验；lobby 客户端发现不了统一服务端 | 产品主人裁决 → 统一为 `_hermitix._tcp.local.`（服务端+media 现状） | 设置页手动填地址兜底 |
| reqwest 0.11(media/vision) vs 0.12(lobby+htpc) | S2 | 统一须改 media/vision 全部网络代码；融合方案 §1.1「依赖已对齐」表述失实 | M1 先统一到 0.12 并跑全链验证脚本 | 暂留双版本，二期统一 |
| lobby sqlx 0.8 vs 计划 rusqlite 0.29/r2d2 | S1 | hermit-db 查询层重写（lobby 20k 行主要由此支撑） | 架构师二选一并出 ADR；建议保留 lobby 独立 DB 适配层 | 拆两个 cache 实现，功能不回归优先 |
| 迁移=功能回退（目录中心/管理后台/同步/截图录制无功能点条目） | S1 | 现有用户可见功能消失 | pm-01 已补 LOB-25~28 条目并定级 | 新条目纳入 M2/M5 范围 |
| 单人 + AI 产能高估（docs 原 3 周 P0） | S1 | 里程碑连环延期、质量门禁被跳过 | 采用 pm-02 的 M0~M6 分期 + 每期出口准则 | 出口未达不发版 |
| 详情卡深度不足（102/107 <900 字符） | S1 | AI 代理只能猜，返修率高 | pm-03 D2 门：Must 卡补齐至可执行深度 | 拆分子卡 |
| 外网服务边界混浊（刮削/TTS/地图/Steam API/推荐） | S2 | 与「家庭内网定位」冲突，也可能法务风险 | 产品主人出外联白名单（见 T18） | 默认全部内网，外联须 ADR |
| 多设备播放进度复合键/冲突合并已在服务端 schema 落实，客户端三端实现不一 | S2 | 续播精度不达标（<5s） | M1 迁移时统一心跳表语义（流程F/G） | updated_at 较新者胜 |
| 配置迁移（三客户端→统一 config.toml） | S2 | 用户设置重置 | ConfigStore 版本号 + migrate_vN 单测（新域接入指南 §6 坑位表） | 备份+重置默认+上报 |
| hermitix-learn（服务端 learn-plugin 808 行 + 空目录）定位不清 | S3 | 范围蔓延 | 明确排除或单独立项 | 本次排除 |

## 6. 待确认清单（不自行拍平，逐条待产品主人/架构师裁决）

| # | 事项 | 证据 | 建议默认值（待确认） |
|---|---|---|---|
| T1 | API 端点总数：54 还是 53 | README=54、audit_trace api_defined=54、终审材料=「53 个（含 2.9 补录 13 个）」 | 以脚本 54 为准（55 个标题行去重后恰为 54） |
| T2 | 业务流程 21 还是 23 | 融合方案.md 头部=21；README=23；audit flows_found=23（A~W） | 以 23 为准，改融合方案 |
| T3 | P0 集合 46 还是 48 | 索引 §3/终审材料=46；audit p0_count=48、人工枚举=48 | 以 48 为准（直接影响首发范围） |
| T4 | mDNS 服务类型 | 写 `_hermitix-htpc._tcp.local.`；服务端+media 实为 `_hermitix._tcp.local.`；lobby 为 `_hermitix-lobby._tcp.local.` | 统一 `_hermitix._tcp.local.` |
| T5 | music/book 服务端插件已存在（1449/903 行）是否纳入 | 融合方案 §1.1 写「规划中」 | music/book 纳入 beta（M4/M5），learn 排除 |
| T6 | MUS-24 社交分享与排除边界冲突 | 需求走查 §5「社交广播类一律不引入」 | 裁剪外部分享/Scrobble，仅保留家庭内共听（并入 MUS-03） |
| T7 | 走查场景计数 10 还是 11 | 需求走查自称 10 个、实列 R1~R10+R10.5 | 按 11 行覆盖 |
| T8 | 场景链计数 12 还是 15 | README/索引/质量门禁写 12 条；功能协作实列 S1~S15 | 以 15 为准（含 S13/S14/S15 新增链） |
| T9 | stable 渠道 = full(5 域) 还是新增 standard(3 域) | 融合方案 §9「P0 仅发 3 域」与 stable=full 矛盾 | 新增 standard，stable 对应 standard |
| T10 | VIS-16 服务端 captions/slideshow-config 端点不存在 | vision-plugin 无此端点（docs 2.3a/2.3b） | M3 用客户端兜底；服务端端点列 M4+ |
| T11 | MUS-12 位完美是否保留 P0 | 原 P0，家庭场景不需要 | 本期 Won't（如产品主人坚持则单独立项） |
| T12 | reqwest 统一 0.12 还是双版本 | media/vision=0.11、lobby=0.12 | M1 统一 0.12 |
| T13 | lobby 数据库 sqlx→rusqlite 还是保留独立层 | hermit-db 用 sqlx 0.8；计划 rusqlite 0.29 | 保留 lobby 独立 DB 适配层（保功能优先） |
| T14 | 旧三客户端仓库去向（归档 tag/删除） | 迁移后 crates 与其并存 | 迁移完成后打归档 tag 保留只读 |
| T15 | ADR-001~004 编号缺失/3 个文件 H1 错标 | 决策记录目录实读 | 修正 H1 + 补编号，纳入 M0 勘误 |
| T16 | VIS-35 依赖服务端软删语义 | docs 说 VIS-23 即真删 | 若无服务端软删，客户端回收站+服务端补 deleted_at 二选一 |
| T17 | 媒体库路径/转码档位/刮割源归属 | 需求走查说归服务端；服务端 media-plugin 确有 /api/transcode/profiles CRUD | 全部归服务端 web-console，客户端只读跳转 |
| T18 | 外网服务外联白名单（Douban/Calibre/MusicBrainz/ScreenScraper/Steam Web API/Edge TTS/地图瓦片/Last.fm） | 与内网定位冲突 | 默认全禁，逐项 ADR 开后门 |
| T19 | 爷爷 Profile（R5）是否正式纳入 | 需求走查有 R5 但 Profile 命名只有 dad/kid/mom | 纳入为可选 Profile（COM-10 大字必须做） |
| T20 | 契约基线所有权（客户端 vs 服务端） | server contracts 只有 media/lobby baseline | 架构师+后端共建，M1 起每域交付前 diff 归档 |

---

## 7. arch-08 裁决闭环记录（system-architect，2026-11-25 更新）

以下原「待确认」项已由 system-architect 裁决，需求侧据此备案，不再重复开放：

| 原编号 | 项 | 裁决结论 | 对需求侧影响 |
|---|---|---|---|
| T4 | mDNS 服务类型 | 统一 `_hermitix._tcp.local.`（服务端 DiscoveryAnnouncement.java:13 钦定，类注释明载「合并旧 lobby/media 两个类型」）；lobby discovery 的 mdns_sd 实现/兜底/单测整体保留，仅改 SERVICE_TYPE 值 | COM-02 可在 M2 正常验收；R10.5 kiosk 链无阻塞 |
| T12 | reqwest 版本 | 统一 0.12 维持（融合方案 §1.1「已对齐」失实已被举证） | M1 迁移含 media/vision 网络层适配，工时计入 |
| T13 | lobby DB 栈 | 两步走：目标 rusqlite 主线不变（消除双 SQLite 链接），但首发为域内 `trait LobbyDb` 适配层 + sqlx 实现（域内专属依赖合法，接入指南 §2.1 明许，不违反 R1/R2），rusqlite 实现移 W4+ backlog；以 hermit-db 现有 5 个测试文件为验收红线 | LOB-27 同步与 LOB-15 存档不受影响；M2 lobby 迁移范围从「重写 4~5 天」降为「适配层抽取 3~4 天」 |
| T1 | API 契约口径 | docs 54 端点降级「参考稿」；唯一实现基线 = contracts/{media,lobby}-contract-baseline.txt + 各插件路由源码 + 备份/旧项目-20261127/hermitix-lobby/contracts/openapi.json；W0(S1.5) 插入「契约盘点」任务卡，每端点记录路径/方法/信封形态/实体命名/错误码，作为 S2 net 动工前置门禁 | pm-01 所有「契约基线化」标注与该裁决一致；M4/M5 music/book 契约差异清单按同一格式产出 |
| — | 架构设计 §3.3「同模式」占位 | 确认为 S1 级缺口，并入契约盘点一并向 system-architect 补齐 | pm-01 中三域「契约缺失」结论闭环，无需需求侧另行处理 |
| — | crates/ 不存在 | 已知 S0 骨架任务（架构侧处理），非需求侧缺口 | 需求侧不再单列风险 |
| — | 域边界归属 | scanner/steam/emulator/metadata 归并入 hermitix-lobby 内部子模块，与 arch-02/arch-04 一致 | pm-04 §1 建议被采纳，维持不变 |

**新增并入口径（并入 §2 域间依赖契约）**：`hermitix-net::download`（CORE-03）为全域下载唯一实现（素材取自 hermit-sync downloader）；`hermitix-lobby` 不得保留第二套下载引擎——对应 MED-22 / BOO-25 / LOB-25 三条功能点共用同一底层，红线为 `cargo deny check` + 代码评审禁重复。
