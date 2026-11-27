# pm-02 MVP 范围定义与迭代分期

## 1. Feature Flag 分层（沿用 docs 拓扑，建议新增 standard 渠道）

docs 现定义（融合方案 §7 / 发布流程 §1.2）：`default = ["media","vision"]`；minimal=media+vision(~45MB)、stable=full(~70MB)、beta=full(~80MB)、nightly=full(~70MB)、headless=核心。

**建议调整（需产品主人确认）**：

| 渠道 | Features | 体积 | 定位 | 理由 |
|---|---|---|---|---|
| headless | 仅 hermitix-core/net/cache | — | CI 冒烟、脚本化 | 已有（--no-default-features） |
| minimal | media, vision | ~45MB | 低配 NAS | 沿用 |
| **standard（新增）** | media, vision, lobby | ~60MB（预估） | **建议作为 stable 正式渠道** | 融合方案 §9 风险控制明示「P0 仅发 media/vision/lobby，music/book 进 beta 默认关闭」，但 stable=full 与该条直接矛盾；新增 standard 消除矛盾 |
| full | standard + music + book | ~70MB | beta（ADR-007 可见性开关默认隐藏 music/book） | 沿用 |
| nightly | full + 实验特性 | ~70MB | 开发者/CI | 沿用 |

> 单人 + AI agents 提示：ADR-007「music/book 编译进包但 beta 前隐藏」意味着 full 构建必须跑 music/book 测试矩阵，CI 时间与返修面上升；建议 beta 前用 `full` 跑通编译+单测即可，不要求集成测全绿（在发布流程 §1.2 质量门禁列注明差异）。

## 2. 迭代分期（适配单人 + AI agents）

执行假设（标注为假设，需主理人确认）：全职投入约 25~30 有效小时/周；AI agents 承担编码/样板/测试初稿，人工负责评审、联调、决策；每张任务卡 0.5~2 人日且**可被单个 AI 代理独立完成**（输入=详情卡/流程/API 基线，产出=cargo 命令可验证）；docs 原「3 周 P0」不可信（W1 要求单人提取 5 个共用 crate + 迁移 2 个 15k/12k 行客户端 + 打通 Guard + 打包，实测至少 4~6 周）。

### M0（1 周）基建止血：让 workspace 真能编译 + docs 有基线
- 范围：落地 hermitix-htpc/Cargo.toml 已声明但不存在的 crates/{core,net,cache,ui,settings,media,vision,music,book,lobby} 与 app/（现状：`cargo check --workspace` 必然失败）；hermitix-core 最小切片（error/config/constants/guard/profile/lifecycle/panic）；docs 全部入库 git 并打基线 tag `docs-v1.1-frozen`；修 check_docs.py 当前 FAIL（质量门禁.md 引用不存在的 研发流程/README.md、研发流程/评审模板/阶段门评审.md）。
- 出口准则：`cargo check --workspace --features headless` 通过；`python docs/质量保证/check_docs.py` 退出码 0；docs 打 tag；P0/P1 报告归档。
- AI 代理可独立完成率：高（脚手架 + 勘误）。

### M1（2 周）双域可用：minimal 渠道「能装、能切、不崩」
- 范围：hermitix-media / hermitix-vision 由 client/desktop/pc-windows 迁为 crates/（reqwest 0.11→0.12 统一，见 pm-04 风险 R2）；DomainLifecycle 全量实现；四类 Guard；INT-01~05 域切换/快捷键/媒体会话/冒烟；COM-01/02/08 随迁；minimal 渠道打包（MSI/ZIP + SHA256，暂不签名）。
- 出口准则：`cargo build --release --features media,vision` 通过且体积 <45MB；冷启动 P95 <3s；4K 播放↔相册切换 ×100 零崩溃零死锁、单次 <500ms；Guard 并发抢占单测通过；安装/卸载/重装全流程绿。
- 对标 docs W1（原计划 1 周）→ 2 周。

### M2（2~3 周）三域 + 统一能力：lobby 迁入 + COM 全家桶
- 范围：hermitix-lobby 迁入（先裁决 sqlx→rusqlite 或保留独立 DB 层，见 pm-04 R3）；COM-03/04/05/06/07/11（注意：COM-11 必须在本期，docs 却排到 W3-D5，按 pm-01 结论修正）；COM-12 家长控制三域过滤钩子；LOB-27 同步纳入；统一设置/搜索/通知。
- 出口准则：S1（接入）、S13（首页）、S14（kid 受限）三链双人走查差异 ≤2 处；kid Profile 在 media/vision/lobby 三域过滤+时长锁定+PIN 延长生效；dad/kid/mom 三实例并行零串扰；`cargo deny check` 0 域间依赖；单域 CI 矩阵全绿。
- 关键依赖：服务端 mDNS 服务类型统一（pm-01 COM-02 S1 项）须先裁决，否则发现功能不可验。

### M3（2~3 周）家庭场景闭环 + v0.2.0 standard 发布
- 范围：VIS-16 放映闭环（**客户端兜底解说**：直接读 /api/vision/photo/{id} 的 description/annotations；服务端 captions 端点列 M4+）；VIS-35 回收站；MED-25 跳片头片尾（服务端无标记则降级手动跳转）；COM-13 kiosk/开机自启/托盘；COM-10 键盘/遥控导航补齐；COM-14 屏保（复用放映引擎）；packaging/signing/updater（无 EV 证书则降级「检测+手动下载」）；用户手册完稿。
- 出口准则：R1/R2/R3/R4/R6/R10.5 六个走查场景双人独立走查差异 ≤2 且均为措辞问题；MSI 安装/更新/回滚演练绿；standard 渠道体积 <60MB（假设值，需实测校准）；发布检查清单全项打钩；P5 产品主人签发。
- 出口即对外版本：v0.2.0 standard（media+vision+lobby）。

### M4（3 周）音乐领域 beta：契约基线化优先于功能
- 范围：先产出 music 契约基线（docs §2.4 vs music-plugin 实测端点逐条对齐，登记差异清单）；MUS-01/03/15/16 + MUS-04；歌词同步复用 CaptionSync 模式；COM-11 音乐卡片；full 渠道构建含 music 且默认隐藏。
- 出口准则：R7（厨房听歌）场景通过；服务端/客户端契约差异清零或有 ADR 记录；beta 渠道可安装、music 入口对普通用户隐藏、对 beta 用户可见。

### M5（3 周）书籍领域 beta
- 范围：book 契约基线化（裁决 /api/books vs /api/book/items 命名，二选一并改一侧）；BOO-01/04/11(EPUB+CBZ)/12/13；BOO-24 想读清单；BOO-25 离线下载。
- 出口准则：R8/S8（孩子阅读，朗读→翻页→书签）场景通过；EPUB 与 CBZ 渲染单测覆盖。

### M6（弹性）增值与 P2 池（按 RICE 排）
- 候选：VIS-33 人脸、VIS-13 色彩管理、VIS-22/24、MED-22/24/26/27、BOO-14/15/16/21/22、LOB-25 目录中心、LOB-26 管理后台、服务端 captions 端点 + VIS-16 解说服务端化、COM-14 增强、COM-12 扩到 music/book。

## 3. Epic 级 RICE 打分（排期依据）

口径：Reach=直接受益的走查场景数（R1~R10.5，共 11 行，见 pm-03 待确认 T7）；Impact=0.5(小)/1(中)/2(大)/3(硬需求)；Confidence=0.8(有代码资产可迁)/0.6(有规格无实现)/0.4(需新建契约)/0.3(外部依赖)；Effort=人月。

| Epic | 场景覆盖 | R | I | C | E(人月) | RICE | 落点 |
|---|---|---|---|---|---|---|---|
| E1 双域迁移+Guard+域切换 | R1,R4,R10.5 | 3 | 3 | 0.8 | 0.5 | 14.4 | M1 |
| E2 lobby 迁移+统一 COM-01~08 | R3,R8,R10 | 3 | 3 | 0.8 | 0.7 | 10.3 | M2 |
| E3 COM-11 首页聚合 | R1 | 1 | 2 | 0.6 | 0.15 | 13.3 | M2 |
| E4 COM-12 跨域家长控制 | R3 | 1 | 3 | 0.6 | 0.25 | 12.0 | M2~M3 |
| E5 VIS-16 放映闭环 | R2,R5,R6 | 3 | 2 | 0.6 | 0.3 | 12.0 | M3 |
| E6 COM-13 客厅常驻 | R10.5 | 1 | 2 | 0.6 | 0.2 | 10.0 | M3 |
| E7 VIS-35 回收站 | R2 | 1 | 2 | 0.8 | 0.1 | 16.0 | M3 |
| E8 音乐领域 beta | R7 | 1 | 2 | 0.4 | 0.7 | 2.3 | M4 |
| E9 书籍领域 beta | R8 | 1 | 2 | 0.4 | 0.7 | 2.3 | M5 |
| E10 P2 池 | — | — | — | — | — | 按项 | M6 |

## 4. 本期明确不做（Out of Scope）

| 项 | 不做原因 |
|---|---|
| MUS-12 位完美 / MUS-21 电台 / MUS-24 社交分享 / BOO-23 TTS 生成 / LOB-16 远程畅玩 / VIS-14 示波器 / VIS-34 分支版控 / MED-07 推荐 | 外网依赖或过度设计与家庭内网定位冲突，或无资源（详见 pm-01） |
| hermitix-muse | 融合方案 §排除项目，独立维护 |
| 服务端 captions/slideshow-config 端点开发 | 属服务端 backlog（VIS-16 客户端兜底先行） |
| WASM 插件域（架构设计 §13.1） | 无第三方插件生态需求 |
| Android/TV 客户端（lobby poc/android-*、media client/tv/androidtv） | 本次为 Windows HTPC 统一客户端 |
| 分屏/多窗双域同屏（功能共存 §2 末行 P2 预留） | 首版单焦点（架构 §13） |
| OpenAPI 机器可读契约全量生成 | 终审材料已列为遗留（W1-D4 逐域生成）→ 随 M1~M5 契约基线化推进 |

---

## 5. arch-08 裁决对分期的修正（2026-11-25）

- **M0 出口准则新增**：契约盘点清单归档（对应 system-architect 的 W0/S1.5 任务卡）——以 `hermitix-htpc-server/contracts/{media,lobby}-contract-baseline.txt` + 各插件路由源码 + `备份/旧项目-20261127/hermitix-lobby/contracts/openapi.json` 为唯一实现基线，逐端点记录路径/方法/信封形态/实体命名/错误码；此清单为 net 层（S2）动工的前置门禁，未归档不得进入 M1。docs 接口契约 54 端点定位为「参考稿」，不作为验收依据。
- **M2 范围修正**：lobby 迁移由「重写 hermit-db 为 rusqlite」改为「抽取域内 `trait LobbyDb` 适配层 + sqlx 实现」， rusqlite 实现移 W4+ backlog；验收红线沿用 hermit-db 现有 5 个测试文件；排期从 4~5 人日降为 3~4 人日，释放的 1~2 人日用于 COM-11 提前落位（原 docs 排期错位已修正）。
- **M2 前置条件确认**：mDNS 服务类型统一为 `_hermitix._tcp.local.`（服务端钦定值），lobby 仅改常量不改实现——COM-02 与 S15 链可正常验收。
- **不变项**：M1 reqwest 统一 0.12；M4/M5 music/book 契约差异清单格式与契约盘点一致；MED-22/BOO-25/LOB-25 共用 `hermitix-net::download` 唯一下载实现（红线：cargo deny + 评审禁重复）。
