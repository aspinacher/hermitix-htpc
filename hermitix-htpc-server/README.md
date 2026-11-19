# hermitix-htpc-server

hermitix 项目簇统一插件化服务端：**单体宿主 + 插件 jar**。每个项目域（lobby、media；未来 book/learn/music/vision/docs）是一个插件 jar，登录等公共能力也是独立插件；服务端提供网页页面（平台控制台 + 插件 web 资源）；容器化部署。

## 技术约束（硬性）
- JDK 25（maven.compiler.release=25，发挥 JDK25 特性）
- 全面禁用 Spring（含 mybatis-spring）
- 服务端一律 Netty；持久化 MySQL 8 + MyBatis（XML mapper）+ HikariCP + Flyway
- 日志 SLF4J 2 + Logback；JSON 唯一 Jackson 系；配置 snakeyaml
- 响应信封 {code,message,data,traceId}
- 桌面客户端 Rust + GTK4

## 文档
- 设计方案：docs/00-总览.md ～ docs/07-Go公共工具设计.md
- 调研底稿：docs/inputs/（两服务端盘点、辅助测试工具、插件架构最佳实践）
- 实施计划与单元：docs/05-分期与最小可执行单元.md；验证：docs/06-验证与验收.md

## 状态
P0-01 仓库骨架（父 pom + 规范文件）。后续按 docs/05 MUE 推进。
