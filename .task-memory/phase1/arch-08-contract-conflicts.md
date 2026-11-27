# 架构重构方案 · 第 8 部分：PM 提交的四项冲突裁决（对 arch-01~07 的补充与修订）

> 触发：scenario-product-manager 的 pm-04-arch-input-risks.md 提出 4 项与架构直接相关的冲突。本文件逐项裁决，并引用我方新取证的服务端源码。凡本文件与 arch-01~07 表述不一致处，**以本文件为准**（已标注修订）。

---

## 8.1 API 契约基线：裁决「以服务端实测契约为唯一基线重建，docs 接口契约降级为参考稿」

- **事实**：PM 举证 docs 接口契约 §2 的 54 端点与服务端实现系统性不符（media 实为 `GET /api/media`、`POST /api/playback/record|history`、`/api/transcode(+/{taskId})`；music 无 lyrics 端点；vision 为 `/api/vision/photo/{id}` 单数形态且无 captions/slideshow-config；book 无 annotations 端点）。**架构侧影响巨大**：net::client 与各域 api.rs 门面的 URL/信封/实体形态若按 docs 写，= 系统性返工。
- **可复用资产（已抽验存在）**：`hermitix-htpc-server/contracts/media-contract-baseline.txt`（P1-09 冻结契约基线，含信封 {code,message}、实体平铺、Range 语义约定）与 `contracts/lobby-contract-baseline.txt`；另有 `备份/旧项目-20261127/hermitix-lobby/contracts/openapi.json`。
- **裁决**：
  1. **基线来源**：以服务端 contracts/*baseline + 各插件路由源码 + lobby/contracts/openapi.json 为唯一实现基线；docs/架构设计/接口契约.md 的 54 端点表标注「参考稿，实现以服务端契约为准」（文档侧修订由 PM 落）。
  2. **插入契约盘点任务（S1.5，排入 W0）**：产出「端点核对表」——每端点记录 路径/方法/信封形态（{code,data} vs 平铺）/实体命名（camelCase vs 平铺）/错误码，由域 api 门面消费。这是 S2 net 动工的前置门禁。
  3. **对既有结论的修订**：arch-02 链 2/3 中 api 调用保持「门面模式」不变，但**具体 URL 一律以契约盘点表为准**，架构文档不再预设路径形态（原 arch-02 引用的 /api/media/{id}/play 等示例同步作废）。
  4. docs 架构设计 §3.3 对 music/book/lobby 三域接口只有一句「同模式」占位（PM 指出）——纳入契约盘点一并补齐，S1 级缺口确认。

## 8.2 DB 栈冲突：裁决「ADR-004 修订为两步走——目标 rusqlite 不变，lobby 首发保留 sqlx 适配层」

- PM 建议默认值：保留 lobby 独立 DB 适配层（功能不回归优先），最终由我裁决。
- **裁决（修订 arch-03 ADR-004「重写」与 arch-04 W3「rusqlite 重写」的排期表述）**：
  1. **目标态维持 rusqlite 主线**：workspace 共用层（hermitix-cache）仍为 rusqlite+r2d2；长期消除双 SQLite 链接（sqlx sqlite 与 rusqlite bundled 各链一份 libsqlite3-sys，体积与构建时间双输）——此理由不变。
  2. **迁移策略采纳 PM 的适配层方案**：hermitix-lobby 内 hermit-db 重写为「域内 DB 适配层」——`trait LobbyDb`（games/sync/stats/covers/steam-items 各仓储方法），首发实现用 sqlx（**域内专属依赖合法**：接入指南/新域接入.md §2.1 明许「域专属依赖」，不违反 R1/R2 白名单——R1/R2 只管 crate 间方向，不管域 crate 自选依赖）， rusqlite 实现作为 W4+ 迭代项在同一 trait 后重写。
  3. **安全网**：hermit-db 现有 5 个测试文件（games_ui_test/steam_items_test/tags_test/local_cover_test/stats_test）先随搬迁落到 备份/旧项目-20261127/hermitix-lobby/tests/，作为 rusqlite 重写的验收红线。
  4. **排期影响**：arch-04 W3「rusqlite 重写 4~5 天」降级为「适配层抽取 3~4 天（sqlx 首发可用）」；rusqlite 重写移入 W4+ backlog，不与发布门禁挂钩。功能不回归优先。
- 被否备选不变：sled/redb（无 SQL 检索）、sqlx 上收入共用层（违背 R3：net/cache/ui/settings 只准依赖 core 的设计，且把域级依赖泄漏进共用层）。

## 8.3 mDNS 服务类型：原【待确认 #1】现裁决统一为 `_hermitix._tcp.local.`

- **新取证（服务端源码钦定）**：hermitix-htpc-server/plugins/discovery/src/main/java/com/bb_docs/hermitix/discovery/DiscoveryAnnouncement.java:13 `public static final String SERVICE_TYPE = "_hermitix._tcp.local."`，且类注释载明「统一服务类型 _hermitix._tcp.local.（合并旧 lobby/media 两个类型）」。
- **裁决**：core::constants::SERVICE_TYPE = `_hermitix._tcp.local.`（与 PM 建议一致）。lobby/crates/hermit-client/src/discovery.rs:14 的 `_hermitix-lobby._tcp.local.` 改此值（其 mdns_sd 实现、TCP 兜底、缓存/冷却、6 个单测整体保留）；docs 融合方案 §3.2 与接口契约的 `_hermitix-htpc._tcp.local.` 作废修订。
- 此闭环了 arch-07 待确认 #1（服务端负责人→源码自证，无需再问）。

## 8.4 reqwest 版本与下载引擎去重：裁决「统一 0.12；hermitix-net::download 为下载唯一实现」

- **reqwest**：维持 arch-05 裁决统一 reqwest 0.12（PM 证据链吻合：media/vision 现 0.11、lobby 0.12、htpc 脚手架 0.12；融合方案 §1.1「依赖版本已对齐」表述失实——文档侧修订）。0.11→0.12 对 media/vision 是兼容升级（json/rustls feature 名不变），CI 验证即可；blocking feature 保留给 lobby actor/headless（同 arch-05）。
- **下载引擎去重（CORE-03）**：采纳 PM 警告——hermit-sync 的 downloader（hermit-sync 1,692 行内）与 hermitix-net::download 重复。**裁决：hermitix-net::download 是全域下载唯一实现**（素材取自 hermit-sync downloader 改造）；hermitix-lobby 内不得保留第二套下载引擎，lobby 同步流程改为调用 net::download。写入域边界契约（pm-04 §2 域间依赖契约需含此条）。

## 8.5 对 PM 两条结构性事实的确认

1. hermitix-htpc/Cargo.toml 已声明 11 个成员但 crates/ 目录均不存在——`cargo check --workspace` 必然失败：**已知，即 S0 骨架任务**（arch-04），PM 无需在需求侧处理。
2. docs 架构设计 §3.3 music/book/lobby 三域接口「同模式」一句话占位：确认 S1 级缺口，纳入 8.1-2 契约盘点任务统一补齐。
