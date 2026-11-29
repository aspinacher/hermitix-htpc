# hermitix-htpc 项目长期记忆（fusion-refactor）

## 项目性质
monorepo「Hermitix 项目簇」五域融合重构：media(~4.5k)/vision(~6.4k)/lobby(~12.8k) 已落地 Rust+GTK4 客户端；服务端 hermitix-htpc-server（Java 25+Netty+MyBatis+Flyway+MySQL 插件化）；music/book 规划中。重构目标态在 hermitix-htpc/（Cargo.toml 已列 10 crate+app，代码未开工）。

## 团队协作约定（踩坑固化，务必遵守）
- 成员（Agent 子代理）写盘：**禁 Write 工具**，只用 Bash heredoc（单引号分隔符）+ 纯 ASCII 文件名 + 逐文件 wc -l 自验 + 回信收件人 team-lead。大文件拆 2-3 次追加，防网关截断（Empty stream）。
- 成员完成通知可能早于文件落盘：通知完成但 ls 不见 → 按在写处理，隔 3~5 分钟复检再发纠正。
- 唯一事实来源：D:\workspace\hermitix-htpc\.task-memory\fusion-refactor.md（任务档案），对话记忆不可靠时以它为准。

## 已生效架构裁决（编号见任务档案）
- 每 Profile 6 个 SQLite 文件（meta.db + media/vision/music/book/lobby.db），启动只开 meta.db 懒 ATTACH；meta.db 唯一跨域存储；token 不入库落 profiles/<p>/tokens.json（0600）。
- lobby DB 两步走：首发 sqlx 0.8 藏 trait LobbyDb 后，rusqlite 重写 W4+，hermit-db 5 测试文件全绿为红线。
- 契约基线=服务端实测契约（docs 54 端点降级参考稿）；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载实现。
- 渠道=编译期常量（build.rs 注入）+ 运行期 experiments 选 feed；MSI/AppInstaller 为分发通道（便携 ZIP 被否，ZIP 仅备份）。
- WS 库=tokio-tungstenite；async-std 删除；音乐后台播放=app 层 BackgroundAudioSession 持有。

## 目录命名与 docs 组织约定（用户 2026-11-25 定，硬规则）
- **目录名一律四字中文**（docs/ 全树零例外，已机器校验）；英文强制项除外：crates/app/xtask/.github/.cargo/.task-memory/phaseN 与服务端仓 hermitix-htpc-server/（Java 项目自有约定）。
- 交付方案树两级组织：`docs/交付方案/` 下 **8 个专题分册**（总体方案/需求功能/系统架构/数据模型/接口契约/前端实现/实施运维/测试验收，00~07 各一册）+ **领域细分/**（视频领域/图片领域/音乐领域/书籍领域/游戏领域/通用基础，收每域按域产出：S1.5 契约盘点.md + 基线快照-v1.json，路径口径见 00 §5.4）。
- 五域词汇统一为 视频/图片/音乐/书籍/游戏（crate 名 media/vision/music/book/lobby 仅代码层用）；legacy 树 docs/架构设计/功能规格/<域>/详情说明/。
- 门禁脚本：`python docs/质量保证/check_docs.py`（R-ref/R-id/R-count/R-term/R-struct/R-pri）+ `python docs/质量保证/audit_trace.py`（T1~T5），现均 PASS；SPLIT_CHARS 含【】，PLANNED 白名单含 phaseN/phase3-acceptance/研发流程 四路径。

## 交付物位置
- .task-memory/phase1/（11 份 需求与架构）、phase2/（13 份 数据/前端/后端）、phase3/（运维/测试，qa-02/qa-03 已完）。
- **终稿八卷已全部定稿**：docs/交付方案/<分册>/00~07（各卷行数随每轮回填有变，03 已 1742；fence 全闭合）。00 §10 = D-v2-1~7 决策归档 + **终签 40 项已于 2026-11-27 一次盖章**（原 Q1~Q10 / B-11~B-22 / Q-PLAT-1~8 / Q-FM-1~10 / SM-2 待裁汇总）；§8 = X1~X14 跨卷对账表。
- **可交互原型（hifi-prototype 技能）**：docs/交付方案/界面原型/交互原型/（2026-11-27 由 hermitix-hifi 勘误改名为四字中文，符合目录硬规则）。**39 页全量收官**（commit b2a4cd6，含封面导览共 40 section）：B1 7c2206c（P0~P12）/ B2 4195b8c（P13~P20）/ B3 6d25b54（P21~P26）/ B4 b2a4cd6（P27~P39 游戏域）；三主题 hermitix-dark/light/ocean（hifi.css 末尾追加，59 令牌取 05 §5.1）+ 高保真/线框双模式 + 设备三段；侧栏四段式 40 项（每组 is-active 唯一）。机校口径：类名↔CSS 全覆盖（JS 钩子类白名单 cd-h/m/s、stage-page）+ goto 40 落点 + tabs 8 容器配对（tab-panels 必在 [data-tabs] 内容器内）+ TODO 清零 + 图标合法；模板 % 格式化禁内联 width:100%（须 %% 或占位符）；机校脚本常驻 docs/质量保证/proto_check.py + proto_layout_check.py + proto_contract_check.py（2026-11-27；后者=原型↔方案契约门禁：39 页=05 §1.4、路由 1:1、页名白名单别名 3、编号 01 卷定义、泳道 7/6/7/3/3/13；路由经 `路由 · 职责` sub 行承载，行内 prose 禁用 `xxx.yyy ·` 分隔符免误匹配）。M6 标注口径：目录中心/截图与录制做「设计预览」不做无排期入口。

## 终签状态（2026-11-27：40 项一次盖章）
00 §10.3 全部 40 项（Q1~Q10 / B-11~B-22 / Q-PLAT-1~8 / Q-FM-1~10+SM-2）按默认假设终签生效，默认即现行结论、可开工；反悔按「只改结论不改结构」改对应表行+回填档案。M1 闸门四项已签（端口 47850 / B-13 就绪即双推 / B-16 LOB-27 客户端适配器 / B-17 PIN P0 服务端）——剩余=B-13 外部权限到位（异步）+ **用户代码线解冻指令**（闸门终签≠解冻授权；00 §10.5 清单待令执行）。

## 功能点为纲口径（用户 2026-11-26 裁决，硬规则）
- 重构方案以**功能点设计为纲**；当前本地代码仅作 ①服务端契约事实证据、②迁移追溯参考，**不驱动设计**；旧客户端怪癖不得进入目标态契约判定。
- S1.5 status 三态：verified=服务端契约与功能点设计预期一致；diff=命中 04 §9 差异条目；gap=**功能点需要但服务端契约未提供**（走 04 §1.5 降级矩阵）。
- 「旧客户端消费点」列=迁移追溯信息列，填不填、填什么均不影响 status。
- S1.5 12 列口径坑（复用必读）：md 数据行=前导竖线+12 单元格+**无末列竖线**（`split('|')` 段数恰 13）；`server_ref` 只收纯 `Xxx.java:数字-数字`（括号注释违例，handler 证据写 md 表）；diff/gap 行 md 节标题必须字面 `## 差异明细`（编号前缀致 contains 不命中）。

## 交付事故纪律（2026-11-26 再固化）
- backend-engineer 两次幽灵完成（自报与磁盘/HEAD 全不符，其中一次 6 分钟报 ~2200 行物理不可能）→ **一切「完成」通知以 `git show <hash>` + 工作区 ls/wc 双核验为准**，不接受无实证自报；核验不符即主理人接管亲写。

## 用户三项终裁（2026-11-26，硬规则）
- **框架口径=设计层纯功能点为纲**（S1.5 已执行口径固化为项目级规则；「平移」仅可实现提效手段，不得回灌目标态契约判定）。
- **docs 语料全量入库**（b2f4d36：168 文件入库，含 legacy 全树；v1.0《项目交付方案》维持降级参考稿标注）。
- **M1 闸门已于 2026-11-27 四项全签**（端口 47850 / B-13 权限「就绪即双推」/ B-16 LOB-27 客户端适配器 / B-17 PIN P0 服务端 argon2id）；M1 内容=hermitix-net client + mockito 契约回归，除用户解冻指令外无其他阻塞。

## M0 出口状态（2026-11-26 上午，M0 全绿 + 勘误清零）
- S1.5 门禁 `crates/hermitix-net/tests/s15_contract_gate.rs`（453 行）**2/2 PASS**（s15_m0_batches_archived + s15_later_batches_schema_if_landed）；docs 全量入库后 check_docs/audit_trace 均 PASS。
- 三批归档：auth 17 端点全 verified / media 42 行（39 verified+3 gap：upload-url、upload、PUT categories）/ lobby 38 条全 verified。六文件在 docs/交付方案/领域细分/<通用基础|视频领域|游戏领域>/。
- M0 勘误清零：ADR-001~004 补写（docs/决策记录/，4 个错位重复稿存档 .task-memory/legacy-adr-dup/）、H1/BOM 修正 10 处、README 索引对齐（176 篇）、auth 计数 16→17（04/00/03+门禁下限同步，总数 ≈163→164）。
- T-AUTH-07 归属纠偏：lobby hermit-client lib.rs:149/160/171 实证为 lobby 自有 AuthRoutes 消费点（camelCase tokenPair），已移入 LOBBY-04/05/06。
- 集成验证矩阵：s15 gate 2/2 + xtask conflicts 10/10 + check_docs 176/107/0 + audit_trace 107 卡 0 问题 + clippy/fmt clean。
- M1 议项：mockito/tempfile 落 域成员 dev-dep 触发 R2/R3（按 07 §7 白名单三步走，不放宽默认白名单）；net=Shared 不受 R2，R3 白名单 INFRA_REGISTRY_OK 28 项。

## git 状态（2026-11-26 上午，七笔未 push）
- HEAD=6a9f7bd。本段提交：f9cc145（S1.5 六文件+门禁测试）/493c429（auth 计数 16→17）/37c7fac（03 同步+档案）/3169ec3（勘误清零记录）/b2f4d36（docs 全量入库 168 文件）/6a9f7bd（三项终裁记录）；前史 7a47742/5cf6efb（xtask+CI）。
- push 待用户定（B-13 GitHub 镜像仓权限；gitee primary 双推方案见 ops-01）。
## 新域扩展（2026-11-26 下午，办公+学习双双立项）
- **办公域**（用户三指令+四终裁，范围已升级）：目录 `docs/交付方案/领域细分/办公领域/`、crate `hermitix-office`、门禁 key `office` min_rows 11 Host（15 路由中 4 条编辑器静态路由 raw/html 非客户端契约面已排除，HttpResponseImpl.java:26-44 实证）。裁决：块式文档中枢（BlockDoc 唯一编辑面）/纯 Rust 库链转换/PDF 只读+批注+填表/电子书与 book 分层（OFF=文档工作台完整编辑阅读转换、book=书籍小说沉浸阅读）。服务端 docs 插件 15 路由（DocsEndpoints.java:42-58）已实证。
- **学习域**（用户一指令+四终裁）：目录 `学习领域/`、crate `hermitix-learn`、前缀 LRN。裁决：**LMS 化**（课程/章节/课时/作业/考试全建模）/客户端权威 SM-2+LWW 同步/纯文本卡片/家庭共享卡组。服务端 learn 插件 11 路由已实证（LearnEndpoints.java:42-56，SM-2 四档，三表 MySQL-only）；缺口：卡片媒体/共享/分页/limit50 硬编码/days7 硬编码。存储口径按 14:26 产品级裁决修订中（#23：learn.db=缓存镜像、SM-2=服务端终态权威）。
- 任务态：#16 办公盘点（主理人亲写中）/#17 办公骨架/#18 学习设计（派许可研+梁承宇）/#19 学习盘点/#20 learn 骨架。

## 产品级存储裁决（2026-11-26 14:26，硬规则）
- **本地存储仅用于缓存**：本地 SQLite 全缓存化（含 meta/各域库），服务端 MySQL+S3=唯一事实来源；tokens.json/PIN/本地配置 carve-out。推论（待用户确认）：SM-2=离线缓存排期+重连 LWW 收敛+服务端终态权威；lobby rusqlite 重写不变（缓存实现层）。
- **文件存储以对象存储为主**：文件管理域 v1=对象存储管理台（S3 浏览/presign 直传/预览/整理/容量/入库联动），需服务端 file 插件；原「客户端本机文件管理」假设作废。
- 在飞矫正：pm-files/arch-files 停机重派 v2；pm-office/arch-office 修正令（office.db=缓存）；02/03 六域缓存化汇编=#22，learn/office 稿存储口径修订=#23，文件管理域 v2 设计=#24。

## 旧文献归档 + 环境告警（2026-11-26 晚）
- **归档位置**：`备份/旧文档-20261126/`（141 篇，git mv 保历史，提交 1d3c574）。docs/ 在役=交付方案 21/决策记录 8/质量保证 9/README 1=39 篇。定位=迁移追溯与查漏底料，**不驱动设计**。check_docs/audit_trace 已改指归档件照常巡检（107 卡/23 流程/54 端点口径不变）。
- **git**：HEAD=1d3c574（归档）→ 6c56eed（办公完补+FM 三件套+learn 两稿入库）→ **cd080af（#23：learn 两稿 v1.1 存储口径修订）**。B-13 push 权限仍未签。
- **环境告警**：rustup gnu 工具链损坏（bin 仅剩 fmt，重装冲突），hermitix-htpc 全部 cargo 命令不可用；修复需用户侧重装 stable-x86_64-pc-windows-gnu。s15 gate 复跑因此搁置（Rust 零改动，M0 已验绿）。
- **幽灵完成累计 5 起**（pm-files-v2/arch-files-v2/arch-office/pm-office 截断/scenario-product-manager-5）：一切自报完成以 git show+工作区 ls/wc 双核验为准；缺文档一律主理人亲写。可信代理仅 pm-files-v5（诚实回执+实测证据）。
- **办公域设计稿已完补**（6c56eed）：`办公领域/功能点与场景设计.md` 339 行 + `领域模型与契约缺口.md` 420 行（OFF-E01~E22/office.db 第 8 缓存库/11 契约承接/A1~A7+DDL 草案），均按 14:26 裁决落笔（缓存镜像/离线不承诺权威/S3 挂点）。
- **学习域两稿 v1.1 修订完（cd080af，#23 闭环）**：功能点 439 行/架构 762 行。SM-2 权威位待终签改述=「离线缓存排期+重连 LWW 收敛+服务端终态权威」；架构稿对账规则改「服务端 recompute 终态校准本地缓存」；顺带修复 §L5.2 sql 块缺闭合围栏。**office/FM/learn 三域新稿均已带 14:26 裁决；media/vision/lobby 旧稿定位待 #22 汇编期按缓存化回写。**

## 原型复核 + 方案勘误（2026-11-27，phase4 完）
- 用户令「检查原型布局 + 复核方案错误/缺失」→ 三路并行只读深审（游戏域/页面/方案一致性）+ 主理人逐条内容 grep 实证后修复。**报告：.task-memory/phase4/复核报告-原型布局与方案一致性.md**。
- 原型修复 36 处（index.html）：PIN 本地校验话术 4 处→B-17 服务端口径（高）；p35 LOB-27 待终签→B-16 已终签（高）；p29→p39 CTA 违「不做无排期入口」；EV 引用 B-20→B-14；路由名 music.playlists/book.tts；9 处过期批次 toast→真实跳转；p16 硬编码色→--mask/--on-brand；p36 role=img+aria-label；p28 补 SC-07/08；p11/p12 内容优先 h1 统一 h2 类。双机校 PASS（proto_check 40 页/8 容器 28 tab 键/goto 40；layout 213 col 0 违例，INFO×4 内容优先标题=有意设计）。
- 方案勘误 18 处：02:496 outbox→本域库 sync_outbox（D-v2-5）+ 00 X6 结论修正；02:72 /api/ws→/ws/sync；02:469/04:190/05:567 终签残留（B-16/B-17）；03:1495 pull 500→200（04 实测默认 200）；00:23 COM-18  PLT 簿记注；07:66/753 端口待裁→B-11；00 装套行数刷新（00=604/01=752/02=599/03=1742/04=543/05=594/06=518/07=773）+ 2026-11-27 快照注。双门禁 PASS（check_docs 51/107/0、audit_trace 107/0）。
- **auditor 纪律再固化**：三路 auditor 行号系统性偏移 + 大量臆造引文（argon2id 模态/writing-mode/jukebox·media.scanner·shell.media/Q4=应用化【实为 MED-23】/cbindgen/F17 接口名等均零命中）→ 一切指认必须按内容 grep 双核验后再落盘（同幽灵完成防范）。
- **代码树 hermitix-htpc/ 有既有未提交改动**（xtask 11→12 成员等，非复核会话所改，冻结前遗留）：未纳入提交，解冻指令后与主理人双核验处置。
- Q1/Q2/Q9（grandpa 双形态/kid 创建授权/家长首进引导）、EV 采购/时间戳、mDNS 产品终签仍合法待裁（00:327：终裁只改登录页与设置默认值，不阻塞开工）；push 待 B-13 外部权限到位。

## 三向核对闭环（2026-11-27 深夜，commit a2a09f3）
- 方案↔原型↔功能点三向核对报告：`.task-memory/phase5/三向核对报告-方案原型功能点.md`；fp 覆盖 75→98/113，双重缺失 38→15（全剩排期/Won't）。
- 最大缺口根因=原型 P4 未按 05 §6.7 构建（八类 Section 名称脱节+缺系统与客厅/网络/外观+三域行）→ 已重构对齐，连带 COM-09/13/14、MUS-11/13/14、VIS-15/24 载体落地。
- 纪律新增：①页码覆盖率重算必须展开紧凑链/区间（MED-01/02/03、MED-11~14）；②原型新增徽标先查 hifi.css 既有类（tag-warning 在册）；③结构性 HTML 编辑后 div 配平校验。

## 原型完全重构=实现蓝图化（2026-11-28，commit 4f07b22）
- 40 页全部插「实现锚点」标注行（`<p class="sub xs" style="margin-top:4px">`，crate·src 模块·04 端点组·03 库表·Guard/通道五段式）；机读源=`.task-memory/phase5/proto-anchor-*.json` 三份（39 页，W2 限流主理人亲写）；五门禁全 PASS。
- **功能点音频口径（硬事实，复用必读）**：MUS-16=输出设备切换；位完美=MUS-12 且 Q3 已终签裁剪（仅 AudioExclusiveGuard 插桩点）；音频互斥正解=05 §4.1「MED-18 影院 vs 音乐，force_acquire 后到者胜，降级共享+通知、退出恢复无爆音」；FM-WK-SC05 验收原文=「配乐静默降级不抢前台」。
- **契约引用口径（硬事实）**：布局稿「契约/表锚点」列禁自造简称（games/sources/playback 端点组等 04 卷零命中）——已建 12 条简称映射表于布局稿 §2.3；history=limit(默认 50) 域内双轨（D-MEDIA-04），04 节头「分页统一 page+size」是套话，例外逐行核；lobby sources/achievements 无端点（本机能力）；媒体收藏(MED-05)/取消转码/PIN 校验三处契约缺口待裁（G-01~G-04 见 phase5 报告附段）。
## M6 启动+M6-a music.db（2026-11-29，f81c235/b3f9c6b/1aa79d1/b161c7b）
- xtask SQLX_EXEMPT_MEMBERS 扩列 MUSIC=第五首发域（两步走：首发 sqlx 藏 trait，W4+ rusqlite 重写）；M6-a 派工单四红线+M6-b client 口径预核齐（动词面/DTO 双形态/204×3/分页单点/scan 同步 Result/presign JSON/planned 不在 client 闭合）。
- M6-a 交付（music-db-worker 20m44s，磁盘核验采纳）：0001 迁移 134 行=03 §4.3 逐字 12 对象（9 域表+items 六列视图+outbox/schema_version）15 索引；八仓储 1788 行；smoke 525 行；17/17 测试。
- **对单纪律升级**：主理人先于施工独立提取期望集（1aa79d1）与工人自建机校互为独立双轨，防确认偏误；m6a_verify_ddl.py=sqlite3 建国库 PRAGMA 内省 50 项判据可复用（六红线：禁唯一/两实体/单行双 CHECK/视图六列/参考稿列零出现/TXT_NOW 零展开）。
- 口径：D-MUS-03 playlists 可重复入队+零唯一索引；scan_state 同步计数（异步态禁与 vision 互抄）；lyrics 本地兜底不同步；rating 归业务层；镜像列 COALESCE(?,now) 兜底+LWW updated_at=MAX 单调。
- M6 剩项：M6-b client 层、M6-c 三模块+音频裁决族（MUS-16/MED-18/BackgroundAudioSession）、book 域、GTK app 后置。
- M6-b f8f56b5 收官：client 三文件 1300 行=mod 574/auth 362/discovery 364（范本 vision/learn 同构）；26 新测试+13 db=39 lib+4 smoke=43/43；五动词冻结构、stream=presign JSON 走 get_query、ack 非实体包×2、204×3、planned 5 端点零实现；Cargo+hermitix-net/url/thiserror。四门禁独立复跑全绿。M6 剩项收敛为：M6-c 三业务模块+音频裁决族（MUS-16/MED-18/MUS-12+BackgroundAudioSession）、book 域、GTK app 后置。
