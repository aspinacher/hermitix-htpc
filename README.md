# Hermitix 项目簇工作空间（monorepo）

多个项目共存于同一仓库，统一版本管理、统一同步节奏。2026-11-27 目录治理后布局如下。

## 目录总览

| 目录 | 说明 | 技术栈 | 状态 |
|---|---|---|---|
| `hermitix-htpc/` | **统一客户端**（视频/图片/音乐/书籍/游戏 + 办公/学习/文件管理扩展域，单可执行文件） | Rust + GTK4 | M0 骨架期（代码冻结中）；方案见 `docs/`，目标态目录与文件布局见 `docs/交付方案/系统架构/代码目录与文件布局.md` |
| `hermitix-htpc-server/` | **插件化合并服务端**（各项目服务端合并后的统一后端） | Java 25 + Netty + MyBatis + Flyway + MySQL，容器化 | 在役（项目自有约定，英文名） |
| `docs/` | **方案线主交付物**（八卷分册 + 领域细分 + 交互原型 + 决策记录 + 质量门禁） | Markdown / HTML | v2 定稿 + 2026-11-27 复核收口；目录名一律四字中文 |
| `备份/` | 归档区（git mv 保历史，不删档）：`旧文档-20261126/`（141 篇旧文献）+ `旧项目-20261127/`（`hermitix-media`/`hermitix-vision`/`hermitix-lobby` 三个遗留独立仓，仅作迁移追溯，不驱动设计） | — | 归档件继续受门禁巡检 |
| `.task-memory/` | 任务档案（唯一事实来源，fusion-refactor.md 为主簿） | Markdown | 在役 |

## 架构要点

- 客户端 `hermitix-htpc/` 为 Rust workspace：`crates/`（12 crate：core/net/cache/ui/settings/media/vision/music/book/lobby/office）+ `app/`（壳与应用层）+ `xtask/`（独立 workspace）；详见代码布局设计稿。
- 服务端 `hermitix-htpc-server/` 插件化：宿主（`server-host`）负责插件加载、路由分发、统一信封、traceId、健康聚合；每个业务域一个插件 jar，公共能力独立插件（config / data / health / auth）。
- 客户端保持 Rust + GTK4 技术栈，通过 HTTP/WS 与统一后端交互；契约基线 = 服务端实测（`docs/交付方案/接口契约/04-接口契约详设.md`）。
- 服务端方案见 `hermitix-htpc-server/docs/`。

## 命名与归档规则（硬规则）

- **docs/ 目录名一律四字中文**（全树零例外，R-dir 门禁机校）；英文强制项仅在 docs/ 外（`crates/`/`app/`/`xtask/`/`.github/`/`.cargo/`/`phaseN` 与服务端仓 `hermitix-htpc-server/` 自有约定）。
- **docs/ 文件**：中文描述名，不带序号/门牌号/「文档」后缀；ADR 是唯一保留编号的（adr-NNN 空格 短名，业界标准）。
- **归档**：根级 `备份/<日期>-<主题>/` 存放退役文献与遗留仓，git mv 保历史，不删档。
- **功能点卡**：`编号-名称.md` 归位各域 `详情说明/` 目录；域内汇集 `功能一览.md`（107 张旧卡随架构设计树归档，门禁继续巡检）。

## 方案线入口

- 主文档：`docs/交付方案/总体方案/00-主文档-项目交付方案.md`（决策归档 D-v2-1~7 + 终签 40 项）
- 分册 01~07：`docs/交付方案/<需求功能|系统架构|数据模型|接口契约|前端实现|实施运维|测试验收>/`
- 原型：`docs/交付方案/界面原型/交互原型/`（39 页，IA 与页路由口径有效）
- 门禁：`python docs/质量保证/check_docs.py` 等五套（见 `docs/README.md`）
