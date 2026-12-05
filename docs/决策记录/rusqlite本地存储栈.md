# ADR-004: rusqlite 本地存储栈（meta.db 唯一栈 + lobby 两步走例外）

**状态**：已接受 ｜ **日期**：2026-11-26（S1.5 收口勘误补写；原稿随 v1.0 汇编遗失，本文据 03 卷上游事实底座与 §4.5 复原）

## Context

本地存储是客户端的唯一持久真相源（服务端同步为辅）。九文件分片（meta.db + media/vision/music/book/lobby/office/learn/files，2026-12-05 订正：扩展域 office/learn/files 立项后随 03 §1.2 拓扑定稿）+ 启动只开 meta.db 懒 ATTACH 的架构已定；token 不入库（落 `profiles/<p>/tokens.json` 0600）。域 crate 需要稳定的 DB trait 接口面，且 lobby 域有一批现成 rusqlite 测试资产（hermit-db 5 测试文件）可复用。

## Decision

- `meta.db` 与各域 db 的常规栈 = **rusqlite 唯一栈**（`hermitix-cache` 持 `MetaDb` trait，03 §9 接口面）；`journal_mode`/`synchronous` 库属性、`foreign_keys` 连接属性按 03 §2 DDL 脚本一次设置。
- lobby.db 例外两步走：首发 sqlx 0.8 藏 `trait LobbyDb`（域内接口面），W4+ 起 rusqlite 重写后替换实现；表结构 1:1 照抄 hermit-db 0001~0006 迁移（禁表手术），SQL 文本+列序对双栈完全透明。
- 红线：hermit-db 5 个测试文件在双栈演进中全程全绿；trait 接口面（`MetaDb`/`LobbyDb`）不暴露具体栈类型给域 crate。

## Consequences

桌面栈收敛到 rusqlite 一个依赖源（连接池/编译期检查面收窄）；lobby 例外把「域切换栈」的代价关在 trait 之后，域业务代码零改动。代价：W4+ 前 lobby 双栈并存（sqlx 宏 + rusqlite），`xtask conflicts` B3 对 lobby 的 sqlx 例外需保留至重写完成；hermit-db 测试全绿是每迭代必跑红线。
