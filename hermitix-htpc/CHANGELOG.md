# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).


> **尺寸告警线：12,000 UTF-8 字节**（规则22⑪ 追加型母文件）。接近即迁已收口批次至 `CHANGELOG-归档-2026-12-08.md`。

## [Unreleased]

> 已收口批次（壳层持久化 2026-12-05）与已发布版本（v0.1.1）已迁至 `CHANGELOG-归档-2026-12-08.md`。

### Added (方案阶段 2026-11)
- 融合方案 v1.0：docs/ 12 章体系（方案总览/架构/业务流程/API契约/功能点知识库 107 项/界面交互/组件库/代码结构/接入指南/发布流程/用户文档骨架）
- 质量门禁流程 PQ0~P5（07-质量保证）：机器校验 check_docs.py / 追溯审计 audit_trace.py / 冷读者二十问 / 红队四象限 / P5 终审材料包
- ADR-001~008：融合方案/资源互斥/多Profile/懒加载/四通道通信/Guard归属/可见性开关/系统集成
- 107 功能点：六域全覆盖 + 通用基础 16 项（含走查新增 COM-11~15、修订新增 COM-13/14）
- 业务流程 A~W 23 个（逐步可编码规格）；API 端点 53 个（统一信封+多设备复合键）
- 执行计划 80 张任务卡（0.5~2 人日，四要素齐全）+ 功能点→任务映射表

### Fixed (审计修复)
- 播放进度多设备覆盖（schema 复合主键 media_id+device_id）
- API 契约缺 13 个流程引用端点（§2.9 补录）
- stable=full 与 W3 骨架矛盾（ADR-007 功能可见性开关）
- 11 张卡链接层级/文件名规范/索引漏行（P1 机器校验 100+→0）
