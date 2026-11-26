# BOO-02 元数据刮削

> [← 返回 书籍领域一览](../功能一览.md)

| 属性 | 值 |
|------|-----|
| 编号 | BOO-02 |
| 域 | 书籍领域 (hermitix-book) |
| 优先级 | P0 |
| 状态 | 规划中 |

## 一句话定义

Google Books/Open Library/ISBNdb/Douban/本地OPF/Calibre。

## 用户价值

书自动带封面简介目录

## 功能规格

Google Books/Open Library/ISBNdb/Douban/本地OPF/Calibre

## 设计引用

| 维度 | 位置 |
|------|------|
| 交互规格 | `架构设计/界面交互.md` → 界面交互 2.6 |
| 业务流程 | `架构设计/业务流程.md` → 业务流程 O/P |
| API 契约 | `架构设计/接口契约.md` → API 契约 2.5 |
| 配置项 | `config.toml` 对应域 Section |

## 共存约束

后台任务；刮削结果供书架/阅读器/搜索

> 完整判定见 [../../功能共存.md](../../功能共存.md)

## 协作场景

导入的 EPUB 补封面简介

> 场景组合链详见 [../../功能协作.md](../../功能协作.md)
