# hermitix-lobby

游戏管理工具（CS 架构）：桌面客户端 Rust + GTK4（Windows/Linux/macOS），服务端 Java 25 + Netty + MyBatis + MySQL 8.4（无 Spring）。

首个注册用户自动成为**管理员**；管理员可开关注册功能。

## 结构

- `crates/`：Rust 核心
  - hermit-core（DTO/错误/同步协议/脱敏）· hermit-db（SQLite + 迁移 + 查询层）· hermit-platform（密钥库）
  - hermit-sync（游标同步/outbox/下载引擎/安装器/目录客户端）· hermit-scanner（ROM 解析扫描）
  - hermit-emulator（可插拔 backend 框架：RetroArch/standalone + libretro 核心映射）
  - hermit-steam（VDF/ACF 容错解析 + steam:// URI）· hermit-client（HTTP/发现/admin/模板）
- `apps/desktop/`：GTK4 桌面客户端（登录/游戏库网格/详情/最近游玩/设置/冲突中心/模拟器档案/扫描/Ctrl+K 搜索）
- `apps/desktop/`：GTK4 桌面客户端（登录/游戏库网格/详情与资料编辑/首页/最近游玩/设置/管理员控制台/冲突中心/模拟器档案/扫描/Ctrl+K 搜索；目录中心：上传到服务端/已关注筛选/从模板建档）
- `contracts/`：OpenAPI 契约
- `deploy/`：docker-compose（MySQL + server，UDP 发现端口映射）
- `docs/`：技术架构.md（v2.7）、决策记录.md（ADR-001~019）、任务分解.md、规格说明/、执行计划/、快速上手.md、运维手册.md、兼容说明.md、合规说明.md
- `tools/hermitctl`：Go 开发辅助 CLI（status/deploy/client/clean/smoke；见 docs/规格说明/运维工具.md）

## 快速开始（一键）

1. 安装 Docker Desktop
2. 解压发行包，管理员 PowerShell 执行：

       powershell -ExecutionPolicy Bypass -File install.ps1

3. 双击 `client/hermitix-lobby.bat` 启动桌面客户端
4. 设置页：点"自动发现服务端"（或手动填 http://localhost:8082）→ 保存测试
5. 登录页注册（**第一个注册的用户是管理员**）→ 扫描 ROM → 游戏

## 服务发现（ADR-018 v2：mDNS/DNS-SD）

- 服务端 jmDNS 发布 `_hermitix-lobby._tcp.local.`（SRV 端口 + TXT 元数据）；客户端 mDNS-SD 浏览
- **防风暴由协议内建**：known-answer suppression + querier 退避；客户端另加结果缓存 30s / 空结果冷却 5s
- Docker Desktop 组播隔离 → 自动降级 **TCP 子网扫描**（/24 探测 8082/8080，按 `/healthz` 特征确认）
- 容器对外端口经 `HERMIT_DISCOVERY_PUBLICPORT` 注入 SRV；host 网络 profile：`--profile mdns`
- 最终兜底：设置页手动填 IP/域名

## 模拟器集成（可插拔 backend）

| backend | 说明 |
|---|---|
| retroarch | libretro 核心：NES→nestopia、SNES→snes9x、GBA→mgba、街机→fbneo 等 11 系统，自动解析 -L {core} |
| standalone | 独立模拟器直启（Mesen/MAME/PCSX2/Dolphin…） |

服务端按 **OS/arch** 维护模拟器注册表（`GET /api/emulators/templates?os=&arch=`），客户端用 exeHints 探测本机安装建档。新增平台/模拟器 = 服务端加一行模板。

## 测试

| 层 | 测试数 | 命令 |
|---|---:|---|
| Rust workspace | 55+ | `cargo test --workspace` |
| Java 服务端 | 30 | `mvn -B test --file server/pom.xml` |
| E2E 冒烟 | 6 步 | `scripts/e2e-smoke.ps1` |

## 技术栈

- Java 25 · Netty 4.1 · MyBatis 3.5.19 · HikariCP · Password4j (Argon2id) · jjwt · jmDNS · MySQL 8.4（v0.1.5 起移除 Spring）
- Rust edition 2021 · gtk4-rs · libadwaita · sqlx 0.8 · reqwest blocking
- 本地备份：`scripts/backup.ps1`（git bundle + 发行 zip → E:\hermitix-lobby-backup，含恢复演练）
- Android TV：Rust 核心跨平台复用已验证（PoC-A：交叉编译 + APK + 模拟器实测），TV 壳采用原生 UI + JNI（详见 docs/poc-a-report.md）
- Docker compose · deploy/schema-init.sql（V1-V5 合并，Flyway 移除）· /v3/api-docs 最小化 OpenAPI

## 范围与决策

- Android TV 搁置（ADR-017）；恢复前需 PoC-A GTK Android 移植验证
- 服务发现协议评估与防风暴设计（ADR-018）
- 合规：不内置/不分发商业 ROM；官方仓库仅收录可再分发内容（docs/compliance.md）
