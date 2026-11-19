# 调研输入 · hermitix-lobby 服务端盘点（只读）
> 来源：子代理 survey-lobby · 范围：D:\workspace\hermitix-htpc\hermitix-lobby\server（对照 deploy/ 与 crates/hermit-db/migrations）· 方式：只读，未修改文件、未构建 · 日期：2026-11-19

- 工程根目录：D:\workspace\hermitix-htpc\hermitix-lobby\server
- 源码根：src\main\java\com\bb_docs\hermitix\server\（下文类清单均相对此路径）
- 规模：main 43 个 Java 类 + test 12 个测试类；resources 仅 2 个 yml + 7 个 Flyway 风格 SQL（实际 Flyway 已移除）

## 1. 工程身份
- pom：groupId com.bb_docs，artifactId hermitix-lobby-server，version 0.1.0；maven.compiler.release=25；UTF-8
- 打包：maven-shade-plugin 3.6.0（ManifestResourceTransformer，mainClass com.bb_docs.hermitix.server.HermitixLobbyApplication）+ maven-jar-plugin；finalName=hermitix-lobby-server-0.1.0；已有产物 target/hermitix-lobby-server-0.1.0.jar
- 依赖：netty-codec-http/netty-handler 4.1.119.Final；jackson-databind 2.19.0；HikariCP 7.0.2；mybatis 3.5.19；mysql-connector-j 9.2.0；jjwt 0.12.6；password4j 1.8.2；jmdns 3.5.12；bucket4j-core 8.10.1（死依赖）；junit-jupiter 5.12.2；testcontainers mysql 1.20.6（无测试使用）；h2 2.3.232。无 Spring、无 SnakeYAML、无 Flyway 依赖、无 slf4j/logback（仅 jmdns 传递）
- Dockerfile：eclipse-temurin:25-jre-alpine，COPY target/hermitix-lobby-server-0.1.0.jar app.jar（版本硬编码），EXPOSE 8080

## 2. Java 包结构（src/main/java 下 com/bb_docs/hermitix/server/）
- 根 HermitixLobbyApplication：main 入口（Config.fromEnv→Db.init→SyncService→Routes.build→NettyServer.start→MdnsPublisher.start→shutdown hook）
- auth：JwtService（jjwt HS256，sub=userId，claim device）；Argon2Hasher（Argon2id，PHC 串）
- config：Config（纯 record + fromEnv 全环境变量驱动）
- db：Db（SqlSessionFactory 程序化装配+HikariCP+inTx）；Q（裸 JDBC 三原语 one/list/exec）；Users/Devices/Devices2(空占位)/RefreshTokens/Settings/Games/Favorites/Tags/GameTags/EmulatorProfiles/Packages/PackageStore/Pull/SyncJournal —— **全部裸 JDBC，无 mapper 接口/XML/注解**
- discovery：MdnsPublisher（jmdns 发布 _hermitix-lobby._tcp.local.，30s 重试）
- http：ApiException（错误码工厂）；Ctx（请求上下文+响应信号）；HttpHandler（路由分发/404/204/异常分级）；Json/Json2（Jackson）；Middlewares（requestId/auth/rateLimit）；NettyServer（boss=1 worker=max(2,cores)）；Router（方法+路径模板+洋葱中间件）
- scrape：ScreenscraperService（ScreenScraper 代理，Semaphore(1)+1.1s 限流）
- sync：SyncService（push LWW+force+journal 广播）
- web：Routes（总装）；AuthRoutes（register/login/refresh/logout）；AdminRoutes（设置/用户管理/游戏目录+journal）；CatalogRoutes（包目录空桩、emulatorTemplates、steamAppDetails 代理 24h 缓存）；DeviceRoutes；HealthController（/healthz、/api/meta/version，VERSION=0.1.21 常量）；PackageRoutes（包目录/Range 206 下载/管理员发布）；ScrapeRoutes（SS 凭据/抓取/批量，无 requireAdmin）
- ws：WsHub（注册表+广播，帧格式 event|payload）；WsFrameHandler（WS 生命周期）

## 3. Netty 接线
- 启动链：main → Config.fromEnv() → Db.init(url,user,pass,flywayEnabled)（flywayEnabled 被忽略）→ SyncService → Routes.build → NettyServer.start → MdnsPublisher.start → shutdown hook
- EventLoopGroup：boss=NioEventLoopGroup(1)；worker=NioEventLoopGroup(max(2, availableProcessors))
- Pipeline：HttpServerCodec → HttpObjectAggregator(8MB) → ChunkedWriteHandler → WebSocketServerCompressionHandler → WebSocketServerProtocolHandler("/ws/sync") → WsFrameHandler → HttpHandler
- 分发：未命中 404 {status,code,message}；命中未响应 204；Ctx.ResponseSignal/BinarySignal 抛掷写回；ApiException→状态码+错误体；IllegalArgumentException→422；其余→500+printStackTrace
- 路由表：GET /healthz（公开）；GET /api/meta/version（公开）；GET /v3/api-docs（公开，手写极简）；POST /api/auth/register|login|refresh|logout（公开）；GET /api/devices、DELETE /api/devices/{id}（Bearer）；POST /api/sync/push、GET /api/sync/pull（Bearer）；GET /api/catalog/packages?os&arch&channel、/api/catalog/download/{releaseId}（Bearer，Range 206）；/api/admin/packages*（Bearer+handler 内 requireAdmin）；/api/admin/scrape/*（Bearer，无 requireAdmin）；GET /api/catalog/covers/{file}；GET /api/emulators/templates；GET /api/steam/appdetails/{appid}；/api/admin/settings、/api/admin/users*、/api/admin/games*（Bearer+requireAdmin）；WS /ws/sync（无鉴权，全局广播）

## 4. 配置资源
- resources：application.yml、application-local.yml、db/migration/V1..V5、V7、V8（无 V6、无 V9/V10）；无日志框架配置、无静态资源
- application.yml：server.port 8080；spring.datasource.url=h2:mem（Spring 残留）；spring.flyway.enabled=false；logging.pattern 含 %X{requestId:-} —— **代码不读 yml**（无 YAML 依赖），实际生效 Config.fromEnv()
- Config.fromEnv：SERVER_PORT=8080；HERMITIX_DB_URL 默认 jdbc:mysql://mysql:3306/hermit；HERMIT_JWT_SECRET 默认 dev 串；JWT access TTL 3600s/refresh 2592000s；HERMIT_RATELIMIT_CAPACITY=120；HERMIT_FLYWAY=true（传入即弃）；HERMITIX_PACKAGES_DIR=./data/packages

## 5. MyBatis
- 装配 db/Db.java：HikariConfig(maximumPoolSize=16/minimumIdle=2) + Configuration(Environment+mapUnderscoreToCamelCase=true)；inTx=openSession(false)+手动 commit/rollback
- **无 mapper XML、无 mapper 接口、无注解语句**：全部 SQL 为 db/Q.java 裸 JDBC 字符串；注释明示"Flyway 已移除（社区版不支持 MySQL 8.4）"

## 6. 数据库
- 权威 schema：deploy/schema-init.sql（V1–V10 合并，新部署随 mysql 容器初始化）；server resources 迁移 V1–V5/V7/V8 与之双轨
- 表：users/devices/refresh_tokens/games/game_identities/library_sources/library_items(死)/favorites/tags/game_tags/play_sessions(死)/emulator_profile_templates/emulator_profiles/metadata_cache/app_settings/packages/package_releases/artifacts(死)/repo_sources(死)/sync_journal；settings(k,v) 被代码引用但**任何迁移均未建表**
- 命名：InnoDB+utf8mb4；CHAR(36) UUID 主键；同步实体 version/deleted/updated_at；idx_/uq_ 前缀；微秒时间戳
- 客户端对照：crates/hermit-db/migrations/sqlite 0001–0006（rom_files/platform_accounts/core_mappings/scan_jobs/sync_outbox/package_installations）；emulator_profiles 列不完全对齐（客户端有 scope/is_template/package_id，服务端 arch/user_id/system_name）

## 7. 认证
- jjwt 0.12.6：HS256，sub=userId、claim device、access TTL 3600s/refresh 2592000s；**token 无 role 声明、无 kid、无吊销**（仅到期）；默认密钥有 dev 默认值
- password4j Argon2id（memory 65536/iterations 3/parallelism 1）
- 会话：登录建/复用 devices + access JWT + refresh 随机 UUID（sha256 入库、单次轮换、刷新即吊销）；角色=users.role（首用户 admin），admin 端点在 handler 内经 Users.findById 判角色（PackageRoutes/AdminRoutes 有，ScrapeRoutes 无）

## 8. 横切
- 错误信封 {status,code,message}；码表 BAD_REQUEST/UNAUTHORIZED/FORBID/NOT_FOUND/CONFLICT/VALIDATION/RATE_LIMITED/EXTERNAL/INTERNAL + USERNAME_TAKEN/REGISTRATION_CLOSED/ACCOUNT_DISABLED；下载 206/Content-Range
- 日志：**无任何日志框架配置文件**，全部 System.out/err + JDK 默认；requestId 未接入 MDC；无 access log
- jmdns：_hermitix-lobby._tcp.local.，SRV 端口 publicPort>serverPort，TXT 版本硬编码
- 限流：bucket4j 声明未用；实际自研 60s 固定窗口按 X-Real-IP 分桶（ConcurrentHashMap 无淘汰；全请求默认复用 local 桶=全局限流）

## 9. 测试
- src/test 12 类 JUnit5：Argon2HasherTest/JwtServiceTest/RouterTest/ApiExceptionTest/HealthControllerTest/AuthUsernameValidationTest/AdminRoutesTest/UsersMapRowTest/GamesMapRowTest/PackageCatalogH2Test/SyncApplyH2Test/ScreenscraperServiceTest
- 覆盖：H2(MODE=MySQL) 实库测 Packages/Sync；com.sun.net.httpserver 桩测 ScreenScraper；纯单测路由/中间件/错误码；testcontainers 声明未用；无 HTTP 端到端、无路由全表契约测试
- scripts/export-contract.ps1 调用 -Dtest=ContractBaselineTests，但该类不存在（failIfNoTests=false 静默跳过）；contracts/openapi.json 非本仓库生成

## 10. 疑点清单（全部进入 04 §4）
1. 版本号三处不一致：pom/Dockerfile/mdns/OpenAPI=0.1.0，/api/meta/version 报 0.1.21
2. settings(k,v) 表不存在 → scrape settings/match/batch 运行期失败；sspassword 明文存储
3. 迁移序列断裂：resources 缺 V6/V9/V10；schema-init 与迁移双轨
4. 增量 pull 无租户隔离：sync_journal 无 user_id，任何登录用户增量拉取拿到全部用户事件
5. ScrapeRoutes 缺 requireAdmin：任意登录用户可写凭据/启停批量
6. 限流实现与注释不符（固定窗口/信任 X-Real-IP/桶无淘汰）；bucket4j 死依赖
7. application*.yml 未接线（Spring 残留，H2 默认与 env 默认相互矛盾）
8. Flyway 残留（形参/yml/迁移文件均在，引擎已删）
9. Devices2 空占位类
10. SyncService.applyGeneric/entityTable 死代码（含 MyBatis 插值语法写在裸 JDBC 里）；未知实体静默丢弃（default→-1 无冲突反馈）
11. WS 无权限：握手不校验 token，全局广播无定向
12. JWT 默认密钥、无 kid/alg 白名单
13. 死表：artifacts/repo_sources/library_sources/library_items/game_identities/play_sessions
14. dev compose 有 MinIO 但服务端无对象存储代码（制品走本地磁盘 PackageStore）
15. artifact 上传受 8MB 限制，未分片/流式
16. Steam/封面代理缓存与 metadata_cache 两套并存，均无界
17. 客户端/服务端模型偏差：emulator_profiles 列、game_tags 版本列（客户端 LWW vs 服务端单调）
18. export-contract.ps1 指向不存在的 ContractBaselineTests，契约基线无自动化来源
19. Templates 过滤在 Java 侧做（SQL 拉全表后过滤），core_ext/exe_hints 查而不返
