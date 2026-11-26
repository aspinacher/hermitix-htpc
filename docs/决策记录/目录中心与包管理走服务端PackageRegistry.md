# ADR-011: 目录中心与包管理单一权威走服务端 Package Registry（catalog 插件）

**状态**：已接受（2026-11-27 回补件）｜ **日期**：2026-11-27

## Context

LOB-25 目录中心/包管理为迁移保留项（01 §4.2：Should、M5~M6、SC-07）；服务端 catalog 插件已提供完整 Package Registry 能力面——读面 `/api/catalog/packages`、`/api/catalog/covers/{file}`、`/api/catalog/download/{releaseId}`，管理面 `/api/admin/packages`、`/api/admin/packages/{id}`、`/api/admin/packages/{id}/releases`、`/api/admin/packages/releases/{releaseId}/artifact`（lobby S1.5 契约盘点 38 条中 catalog 组逐条实测，05 之外见 `../交付方案/领域细分/游戏领域/契约盘点.md`）；02 §2 进程视图插件清单含 catalog。若客户端不自证权威源，「迁移完成那天就是功能回退那天」（pm-01 筛查结论）。本 ADR 为回补件：该决策自 phase1 起被 pm-01、fe-01、01 §4.2 三处文献引为既有裁决，但文稿缺失；按 M0「ADR-001~004 补写」先例补齐。编号账：009/010 为未用预留，012=学习域同步白名单扩容计划件（学习领域/领域模型与契约缺口 §L7），013=客户端平台矩阵裁决，本件闭合 011。

## Decision

包/版本/封面元数据的唯一事实来源 = 服务端 catalog 插件（Package Registry）。客户端目录中心页（lobby.catalog）纯消费：浏览/安装/更新走 `/api/catalog/*`，不下发第二包源、不本地持久化包元数据权威；管理面操作走 `/api/admin/packages*`，权限模型随服务端 admin 组；制品大文件经 presign 直传（PUT artifact，与 media upload-url 同族）。

## Consequences

LOB-25 有据可迁、无功能回退；包元数据单一事实来源，客户端缓存仅镜像。catalog 插件可用性成为 M5~M6 前置依赖；admin 面纳入服务端属主校验复核批（与 SEC-01~07 同批，解冻后执行）；Package Registry 语义（渠道/版本并存/依赖解析）若需扩展，ADR 编号顺延（013 先例）。