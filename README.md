# hermitix-htpc

Hermitix 项目簇工作空间（monorepo）：多个独立 CS 项目共存于同一仓库，统一版本管理、统一同步节奏。

## 项目一览

| 目录 | 说明 | 技术栈 |
|---|---|---|
| `hermitix-htpc-server/` | **插件化合并服务端**（各项目服务端合并后的统一后端） | Java 25 + Netty + MyBatis + Flyway + MySQL，容器化 |
| `hermitix-htpc/` | **统一客户端**（五域融合：视频/图片/音乐/书籍/游戏，单可执行文件）| Rust + GTK4（方案见 docs/，代码待 P5 冻结后开工）|
| `hermitix-lobby/` | 游戏大厅（客户端 + 服务端） | Rust + GTK4 桌面端；Java 服务端（迁入 hermitix-htpc-server） |
| `hermitix-media/` | 媒体库（客户端 + 服务端） | Rust 桌面端；Java 服务端（迁入 hermitix-htpc-server） |
| `hermitix-book/` | 图书项目（规划中） | 待定 |
| `hermitix-learn/` | 学习项目（规划中） | 待定 |
| `hermitix-music/` | 音乐项目（规划中） | 待定 |
| `hermitix-vision/` | 视觉项目（规划中） | 待定 |
| `hermitix-docs/` | 文档项目（规划中） | 待定 |
| `hermitix-muse/` | **独立创作灵感抽卡项目**（独立服务端，非 HTPC 插件） | Rust + GTK4；Java 25 + Netty + H2/MySQL |

## 架构要点

除 **hermitix-muse** 外，其他项目的服务端合并进 **hermitix-htpc-server** 插件化后端：

- 宿主（`server-host`）负责插件加载、路由分发、统一信封、traceId、健康聚合
- 每个业务域一个插件 jar（lobby / media / …），公共能力也是独立插件（config / data / health / auth）
- 客户端保持各自技术栈（Rust + GTK4），通过 HTTP/WS 与统一后端交互
- `hermitix-muse` 为完全独立的 CS 项目，自带 `hermitix-muse/server`，不注册为 HTPC 插件，也不复用 docs 业务代码

详见 `hermitix-htpc-server/docs/`（方案 00~08 + 调研 inputs/）。

## Git 约定

- 单一仓库统一管理（monorepo），子目录不再保留独立 `.git`
- **构建产物一律不入库**（见 `.gitignore`）：target/ dist/ node_modules/ Cargo.lock / `*.jar` `*.apk` `*.exe` 等
- 提交规范：Conventional Commits（`feat|fix|refactor|perf|docs|test|chore|build(scope): 描述`）
- 同步节奏：阶段门通过立即推送 + 每日定时同步（脚本见 `hermitix-htpc-server/scripts/sync-gitee.ps1`）
- 远程：https://gitee.com/aspinacher/hermitix-htpc.git （remote 名 `gitee`）

## 本地开发

### 服务端（容器化）
```powershell
cd hermitix-htpc-server
$env:JAVA_HOME = 'C:\Users\aspinacher\.jdks\jdk-25.0.5+8'
& 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd' -B test
.\scripts\build.ps1
docker compose up -d
```
宿主端口 `18080`；探活 `http://127.0.0.1:18080/health`。

### 客户端
各项目自行构建（Rust 工具链），服务端地址通过本地设置或启动参数指向 `http://127.0.0.1:18080`。
