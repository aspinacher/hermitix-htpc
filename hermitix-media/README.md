# Hermit Media

CS 架构家庭媒体服务器：Rust+GTK 桌面客户端、Netty+MyBatis Java 服务端、S3 兼容对象存储。
支持对象存储流畅播放、自定义分类、公共 API 元数据采集、自动转码、扫码一键登录、局域网自动发现。

## 技术栈
| 层 | 选型 |
|----|------|
| 桌面客户端 | Rust + GTK 4 + mpv，`client/desktop/pc-windows` |
| 服务端 | Java 25 + Netty 4.1 + MyBatis 3.6 + Flyway，`server` |
| 数据 | MySQL 8 + Redis |
| 对象存储 | RustFS / MinIO / 腾讯 COS / 阿里 OSS（S3 兼容） |
| 其他 | jmdns（mDNS 发现）、AWS SDK S3、FFmpeg（转码） |

> 未使用 Spring 或任何 Web 容器框架。

## 快速开始
```bash
# 1. 启动依赖（MySQL + Redis + RustFS 对象存储）
docker compose -f 部署配置/容器编排.yml up -d

# 2. 构建并启动服务端（需要 JDK 25）
cd server && mvn clean package
java -jar target/hermitix-media-server.jar

# 3. 启动 Windows 客户端（GTK4 运行时，无头验证用 --no-default-features）
cd client/desktop/pc-windows && cargo run
```
一键脚本：`bash 部署脚本/一键部署.sh`

**端到端验证**（自动起依赖容器 + 服务端，走完 14 步核心链路）：
```powershell
# 本机仅装了 Windows PowerShell 5.1（无 pwsh），直接调用脚本即可；
# 若确实装有 PowerShell 7，等价写法为：pwsh -File 部署脚本/全链验证.ps1
& 部署脚本/全链验证.ps1
```

**部署后冒烟**（media 域 13 项：登录、分类 CRUD 往返、上传往返含中文编码断言、子树语义、全自清理）：
```powershell
cd hermitix-htpc-server && ./scripts/media-smoke.ps1
```
非 0 退出码即部署与客户端契约不一致（详见 server 仓库 docs/04-运行手册 §3.1）。

**浏览器播放**：服务端启动后直接访问 `http://localhost:8080/`，内置单文件 Web 播放页
（扫码/粘贴 token 登录、分类筛选、预签名直链播放并自动回落 Range 代理、转码进度、续播记录），
无需任何前端构建工具。

详细说明见 [媒体文档/部署运维/运行指南.md](媒体文档/部署运维/运行指南.md)。

## 目录结构
```
server/                 服务端（Netty + MyBatis，内置 Web 播放页）
client/desktop/pc-windows   Windows 客户端（Rust + GTK4）
client/tv/androidtv     Android TV 客户端（Kotlin + Compose + ExoPlayer，待 SDK 验证）
媒体文档/                   设计与运维文档（中文四字目录）
部署配置/                Docker Compose 等部署编排
部署脚本/                部署、备份、打包、测试、压测脚本
```

文档以中文四字目录组织：架构设计、功能设计、接口规范、任务规划、部署运维、项目总结、示例代码。

## 播放链路
1. 客户端 mDNS 发现服务端 → 登录
2. `POST /api/media/{id}/play` 得到预签名直链（默认直连对象存储，服务端不扛流量）
3. 播放器按需发送 `Range`；无公网场景回落 `GET /api/media/{id}/stream` 服务端 Range 代理
4. moov 未前置的文件由定时转码任务转成 faststart / HLS，保证秒开与流畅