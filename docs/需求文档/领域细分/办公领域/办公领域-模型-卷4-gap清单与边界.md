# 办公领域 · 卷 4（O6 gap 清单 OFF-G01~26 / O7 相邻域边界 / O8 架构修订枚举）

> 母册：领域模型与契约缺口.md（卷 1）。

## O6. gap 编号清单（OFF-G01~G26：G01~G08 需求侧 + G09~G26 架构侧）

> 编号口径（冲撞顺延，同 FM Q-FM 先例）：PM《办公域功能点与场景设计》v1.1 §5.3 已占用 **OFF-G01~G08**（需求侧，以其原文为唯一基线）；本文架构侧缺口自 **OFF-G09** 顺延至 G26。四列口径不变：功能点需要 / 服务端现状（file:line）/ 降级路径（v1）/ 处置建议（M1+），对接 04 §1.5 降级矩阵与 04 §9 待盘点清单。

### O6.1 需求侧 gap 承接登记（PM OFF-G01~G08，架构落点映射）

| PM 编号 | 一句话（PM 原文口径） | 架构承接落点（本文） |
|---|---|---|
| OFF-G01 | 多格式原件上云（upload 仅 pdf/md） | §O5.1/O5.2 双轨；架构侧同源 OFF-G09/G10 |
| OFF-G02 | 块内媒体资产挂点缺失 | O1.4 `image_ref` 阻塞态（本地引用+文本占位，同 PM SC-OFF-03 步4）；S3 asset key M1+ |
| OFF-G03 | block 列表无分页 | 镜像本地分页（§O3.2）；架构侧 OFF-G14 |
| OFF-G04 | 大文件直传 | 代理通道可接受；架构侧 OFF-G15 |
| OFF-G05 | 软删保留期口径 | 本地 tombstone 60 天；架构侧 OFF-G26（Q-OFF-1 后端终裁） |
| OFF-G06 | 家庭共享（跨 Profile） | v1 本地缓存视图+导出分发（同 PM）；OFF-Q5 登记 |
| OFF-G07 | 转换产物上云 | 裁决 O-4=Won't v1（同 PM OFF-31） |
| OFF-G08 | 文档内全文检索 | 客户端本地索引（O1.4 文本层缓存）；架构侧相邻 OFF-G23 |

### O6.2 架构侧 gap（OFF-G09~G26）

| 编号 | 优先级 | 功能点需要 | 服务端/客户端现状 | 降级路径 | 处置建议 | 需求侧对应 |
|------|--------|------------|------------------|----------|----------|------------|
| OFF-G09 | P0 | 17 格式原件跨设备入库 | upload 仅 pdf/md（`DocsEndpoints.java:400-405`） | 客户端本地管线原件本地化（书籍域本地文件模式同款） | V3 DDL + 路由修订（§O5.1/O5.2）+ 契约基线回填 | PM OFF-G01 |
| OFF-G10 | P0 | format 枚举进契约基线/能力声明 | `format VARCHAR(16)` 宽度够、取值域未登记（`V1__docs_schema.sql:8`） | 客户端 capabilities 本地格式矩阵先行 | V3 落地后同步 `基线快照-v1.json` + 04 §9 | PM OFF-G01 |
| OFF-G11 | P0 | office_* 实体跨设备同步 | `SUPPORTED_ENTITIES` 无 office_*（`LobbySyncService.java:49`，L-10 显式拒） | v1 停发 push（flag）+ outbox 本地堆积 | ADR-OFF-01 白名单 + 服务端注册 + B-16 同批 | PM OFF-27 |
| OFF-G12 | P1 | 跨设备 LWW 时间戳标准 | `LocalDateTime` 无时区（:96/:213/:259） | 客户端镜像列归一化 server_updated_at | V3 起 updated_at 明确时区语义（RFC3339） | — |
| OFF-G13 | P1 | PDF/块批注 + 填表服务端契约 | docs 两表无 annotation 实体 | v1 客户端本地优先 + LWW | V4 docs_annotation + 4 路由（§O5.4） | PM OFF-14/15 |
| OFF-G14 | P1 | block 列表分页 | listBlockDocs 全量返回（:220-233） | 客户端 SQLite 镜像 + 本地分页/懒加载块体 | 服务端 limit/offset（M1+） | PM OFF-G03 |
| OFF-G15 | P2 | 大文件直传 | 代理上传 + `upload.max-bytes` 50MB（`DocsConfig.java:37`） | v1 代理可接受（文档体量小） | 预签名直传（对照 media MEDIA-G01/G02） | PM OFF-G04 |
| OFF-G16 | P2 | 存储降级可预期 | degraded 下 ensureAvailable 抛 500（`DocsStorage.java:75-79`） | Host 信封双路识别（04 §2.3） | 降级态专用错误码 + 客户端空态 | PM OFF-26/27 |
| OFF-G17 | P2 | 编辑器静态路由定位 | 4 条 raw 无信封（T-OFFICE-01） | 留证不删；GTK4 原生编辑器不嵌浏览器 | 若内嵌 WebView 再评估契约地位 | — |
| OFF-G18 | P1 | PDF 渲染/填表能力位 | 无（客户端侧） | 文本抽取阅读 + 外部查看器拉起 | 白名单三步走 + FFI 豁免评审（ADR） | PM OFF-07/13/15 |
| OFF-G19 | P1 | EPUB/MOBI/AZW3 阅读解析栈 | 无（客户端侧） | MOBI/AZW3 降 Could（txt 抽取级） | 批次 1/3 白名单动作 + 书籍域共享 ADR | PM OFF-03/04 |
| OFF-G20 | P1 | OOXML↔块模型保真 | 无（客户端侧） | L2/L3 保真 + 导出对话框明示 | zip/quick-xml 批次 1 评审 + 保真级公示 | PM OFF-08/09 |
| OFF-G21 | P1 | 常驻内存预算（N7） | 无（客户端侧） | lazy load + LRU 页缓存 + shutdown 释放 | W1 实测 PDF/OOXML 工作集【待实测】 | PM §7 NFR |
| OFF-G22 | P1 | office 渠道归属 | full 渠道待注册 | standard 不含 office（既定） | feature 常量表 + xtask DOMAINS/CONFLICTS 新断言 | PM OFF-24 |
| OFF-G23 | P1 | 统一搜索收录 office | COM-04 items 视图未登记 office 域 | 本地 items 视图 + meta 聚合读 | 04 §4.6 契约登记 + 集成回填 | PM OFF-G08/20 |
| OFF-G24 | P2 | 阅读态与书籍域边界 | 无（客户端侧） | office 阅读位单写者（书籍域不读） | 双域同 EPUB 进度隔离按 PM §8.2 分层口径执行 | PM OFF-01/04 |
| OFF-G25 | P2 | kid 横切管控 | 文档无分级元数据 | 复用 meta.db 时段/时长管控，域不自分级 | 待 01 §7 Q 族对齐（PM §2 P-K/P-S 横切行） | PM §2 |
| OFF-G26 | P2 | 删除可恢复语义 | DELETE 硬删除（:268-272） | 本地 tombstone 60 天 + 不可恢复提示 | 服务端软删复评（Q-OFF-1）；冲突进 conflict_center | PM OFF-G05/25 |

**统计**：26 条 = PM 需求侧 8（G01~G08）+ 架构侧 18（G09~G26；P0×3=G09/G10/G11，P1×9=G12/G13/G14/G18/G19/G20/G21/G22/G23，P2×6=G15/G16/G17/G24/G25/G26）。

---

## O7. 与相邻域边界

| 域 | 边界划分（裁决口径） | OFF 不做 | 冲突/共用点与处置 |
|----|----------------------|----------|------------------|
| learn（学习） | learn=课程/复习结构化数据；OFF=文档工作台 | OFF 不放课程/卡组/复习队列 | 同属「文档-ish」家族：DB 懒 ATTACH、LWW 同步模式、对账字段三件套同构（learn.db 亦为缓存库） |
| book（书籍） | book=书籍/小说**沉浸阅读主场**（书架/排版/翻页）；OFF=电子书作为**文档**的编辑/阅读/转换 | OFF 不复刻排版引擎/书架管理 | EPUB 两域均可开（OFF=文档工作台视图、book=阅读器视图）；阅读态单写者（OFF 只写 office.db，book 不读，§O6 OFF-G24）；解析候选 crate 共享走 ADR（OFF-G19） |
| media（视频） | media=播放/转码/投屏 | OFF 无播放引擎 | 大文件下载共用 `net::download`（全域唯一）；预签名 URL 复用 cache 缓存 |
| vision（图片） | vision=时间线/查看器/批注 | OFF 不做图片时间线 | 批注交互范式可复用（锚点/侧栏），不共用代码（域间禁函数调用，走 DomainEvent） |
| music（音乐） | 无交集 | — | — |
| lobby（游戏） | 无交集 | — | sync 推送通道现挂 lobby 插件（`/api/sync/push`），OFF office_* 实体须服务端同批注册 |
| files（文件管理，第八域） | files=本机文件管理（浏览/预览/整理）；OFF=格式管线与文档态 | OFF 不做目录树浏览 | files.db=第 9 文件（该域稿落盘后对账）；OFF 的导入源选择器可复用 files 选择器组件（壳层，非域间调用） |
| 通用基础 | 凭据/Profile/Guard/通知 | — | 凭据 carve-out 已在 §O3.6；office 域不持 token 读取路径 |

**六域边界表增量（并入 02 §域边界契约）**：office=「完整文档工作台（编辑/阅读/转换）」一行；块式文档中枢由 `docs_block_doc` 服务端半 + 客户端块编辑器合璧；OOXML/PDF/EPUB/MOBI 格式能力=客户端纯 Rust 管线（服务端仅二进制入库）；批注 v1 客户端本地优先。

---

## O8. 对 02/03 架构的修订枚举

### O8.1 办公域直接修订（主交付）

| # | 修订点 | 位置 | 内容 | 代价 |
|---|--------|------|------|------|
| R-1 | 每 Profile SQLite 6→8 文件 | 02 §2.4 / 03 §DDL | meta.db（跨域缓存索引）+ media/vision/music/book/lobby/learn/**office**=8 文件；office.db=第 8 文件（files 域落盘后第 9）；启动仍只开 meta.db，office 域 load 时懒 ATTACH；**进程内不 DETACH**（对 02 §2.4「unload 后 DETACH」的修订，避免 ATTACH/DETACH 循环后 WAL 句柄复用风险，需 ADR-OFF-02 确认是否全域推广） | 0（复用既有懒 ATTACH 机制） |
| R-2 | 缓存定位 | 02 §2.4 / 03 §9 | 7 个域库（含 learn/office）**全部定位缓存库**；meta.db=跨域缓存索引；rebuild 策略=服务端回灌 | 0 |
| R-3 | crate 10→12 | 02 §2.3 | 增 `hermitix-office` 行（在飞集成）+ `hermitix-learn` 行；app=第 13 成员；xtask DOMAINS/CONFLICTS/REQUIRED_FEATURES 同步 | +1 空壳 |
| R-4 | sync 可冲突实体白名单 6→9 | 02 §5.5 | 增 `office_block_doc`/`office_annotation`/`office_read_state`（ADR-OFF-01；含 LWW+tie-break 策略表 §O3.5） | 服务端 `SUPPORTED_ENTITIES` +3 |
| R-5 | 功能点底盘 112+OFF 族 | 01 §4/§6 | OFF-01~31 簿记（§O9，PM 稿为纲），PM 稿落盘后对账再入 112 计数口径 | 0 |
| R-6 | 域边界新增 office | 02 §域边界契约/O7 增量行 | 办公域定义与「不做」清单 | 0 |
| R-7 | 服务端 V3/V4 迁移清单 | 03 §迁移章节 | `V3__docs_format_ext.sql`（§O5.1）+ `V4__docs_annotation.sql`（§O5.4）+ 4 新路由 + `SUPPORTED_ENTITIES` 扩容 | 后端 3~5 天 |
| R-8 | office.db 缓存库迁移 | 03 §DDL 追加章节 | §O3.2 六表一视图草案（数据建模工程师定稿，含 rev/updated_at 对账列） | 数据线 1~2 天 |
| R-9 | 白名单批次动作 | 07 §7 议项表 + xtask model.rs | zip/quick-xml/pulldown-cmark（批1）；html5ever/lol_html/lopdf/pdfium-render-FFI 豁免（批2）；自研 MOBI 解析器登记（批3）；cbindgen 仅 dev-dep 同流程 | 评审 2 次 + model.rs 变更 |

### O8.2 平台矩阵并入点（ADR-013，移交点逐条已并入对应卷，本节记账）

> 平台矩阵稿 `../平台矩阵/客户端平台矩阵与多端架构.md` §9 已列 10 项移交；本次汇编按「docs only、代码线冻结、只改口径」执行，逐项落点（各卷锚点见该稿 §9 表）：02 §2.3（+hermitix-ffi Shared 层行、app 加「桌面 GTK 壳」限定）／02 §3.1（C 案主裁决条目：否 A=单跨端 UI（23.6k GTK 资产作废+三输入范式不可一套组件树）、否 B=全 GTK4（Android/iOS 无官方支持、macOS OpenGL 已弃用无 Metal））／02 §3.4（cbindgen 仅 dev-dep、07 §7 三步走）／02 §4.5（ffi C ABI 契约条目，MT-1 前置闸门）／03 §9（token carve-out 平台化投影表）／01 §4+§7.2 与 00 §10.3（PLT-01~12 独立簿记不动 112+1、Q-PLAT-1~8 并入待裁）／06 §2.1+§3.5+§6.1（M7 后 M8 MT-1~4 序列、产物矩阵 platform 列、feed 双维 <channel>/<platform>/）／05 §1.4+§5.2（GTK4 壳收窄桌面三平台、TV/移动输入范式指向平台稿 §5）／07 §6.3+L6（真机矩阵扩展，runner 成本挂 Q-PLAT-5）／04 §2（mDNS TXT 增 `voice=1`，COM-18 b 路径本地控制端点标记，不进 /api 契约、S1.5 不登记）。
> 对 OFF 的影响：office 核逻辑（块模型/管线/阅读/批注）走 hermitix-ffi C ABI 跨壳复用，壳层不含业务判断；新增 crate `hermitix-ffi`（Shared 层，零新增第三方运行依赖）计入 R-3 的 10→12 之上为 13 crate 底座 + app；office 无平台专属分支（平台差异只落在壳层与凭据投影）。

---

