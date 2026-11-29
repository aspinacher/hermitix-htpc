# 调研输入 · hermitix-media 服务端与 API 契约盘点（只读）
> 来源：子代理 survey-media · 范围：D:\workspace\hermitix-htpc\hermitix-media（server/、媒体文档/接口规范、部署配置/、部署脚本/）· 方式：只读，未修改文件、未构建 · 日期：2026-11-19

## 1. 工程身份
- pom：groupId=com.hermitix（与规范 com.bb_docs.hermitix 不符）、artifactId=media-server、version=0.1.0、release=25、shade 3.6.2（ServicesResourceTransformer、排除签名、createDependencyReducedPom=false）、mainClass=com.bb_docs.hermitix.media.HermitMediaApp、finalName=hermitix-media-server
- 依赖：netty-handler/codec-http 4.1.138.Final；mybatis 3.6.0；mysql-connector-j 26.10.0；flyway-core+flyway-mysql 13.12.2；jedis 8.0.2；spring-security-crypto 6.2.4（仅 BCrypt）；awssdk s3 2.59.1；jmdns 3.6.5；slf4j-api 2.0.20+jcl-over-slf4j+slf4j-simple(runtime)；jackson-databind+jsr310 2.20.0；junit-jupiter 5.13.4

## 2. Java 包结构（com.bb_docs.hermitix.media，main 40 类）
- 根 HermitMediaApp：装配 Services→mDNS→Netty→关闭钩子→awaitClose
- config AppConfig：application.properties + 同名环境变量覆盖（点/横线→下划线大写）
- db MyBatisFactory：PooledDataSource+Flyway+SqlSessionFactory+query/tx/batch 助手
- db.mapper（7 个注册 + 2 个未注册）：CategoryMapper/MediaLibraryMapper/MediaItemMapper/MediaMetadataMapper/PlaybackMapper/TranscodeMapper/TranscodeProfileMapper（唯一配 XML）+ UserMapper/RememberTokenMapper（未注册，运行期 BindingException）
- model：Category/MediaLibrary/MediaItem/MediaMetadata/PlaybackRecord/TranscodeTask/TranscodeProfile/User/RememberToken（POJO，mapUnderscoreToCamelCase）
- net：HttpNettyServer/HttpServerHandler/HttpRouter/AuthGuard/Reply/Json/RangeSpec/WebPage（内置 SPA+hls.min.js）/Services（10 组件容器）
- service：AuthService（账密+Remember Me）/TokenService（Redis 配对/token/限速）/StorageService（S3 预签名/Range 流/listKeys/建桶）/MediaScanService/MediaKey/MetadataService（TMDB）/DiscoveryService/TranscodeService（ffmpeg 池+回传 S3+master.m3u8）/TranscodeProfileService（DB 为准，8 内置）/TranscodeProfiles（死代码，5 默认不一致）

## 3. Netty 接线
- 启动：main→Services(cfg→db→storage→tokens→metadata→transcodeProfiles→auth→transcode→scan→discovery)→startDiscovery→HttpNettyServer→ShutdownHook
- EventLoopGroup：boss=1；worker=max(2, ioThreads=8)；另 ioPool=newFixedThreadPool(max(4,ioThreads)) 专责流式读写
- Pipeline：HttpServerCodec→HttpObjectAggregator(65536)→ChunkedWriteHandler→HttpServerHandler(router, ioPool)
- 分发：authorize→switch(GET/HEAD 共用/POST/PUT/DELETE/default 405)；match("api/media/{id}") 模板；HEAD headersOnly；异常写 {code,message}；流式走 ioPool 64KB 分块

## 4. API 契约（media 插件必须保持兼容；权威源=媒体文档/接口规范/接口清单.md + 接口规范.md；一致性机制=部署脚本/接口核对.ps1 双向比对，exit 0=一致）
- 关键约定：Authorization: Bearer <access_token>；播放器可用 ?token=；auth.required=false 时 /api 全放行；错误信封 {code,message}；实体为平铺 JSON（非包裹式）；流响应带 Accept-Ranges: bytes 与 Content-Range
- 端点（方法/路径/用途/鉴权）：
  - GET / 或 /index.html 内置 Web 播放页（否）；GET /static/hls.min.js（否）
  - GET /api/discover（否）；GET /api/health（否）
  - POST /api/auth/pair（201 pair_id/qr_code_data/expires_in，同 IP 限速）；GET /api/auth/pair/{id}（pending/bound 含 token/410）；POST /api/auth/pair/{id}/bind（发 7 天 token，重复 410）
  - POST /api/auth/register（201；409 username_exists/email_exists）；POST /api/auth/login（{access_token,token_type,expires_in:604800}；401）；POST /api/auth/login_remember；POST /api/auth/refresh；POST /api/auth/logout；POST /api/auth/auto_login —— 整组 auth 实现中免鉴权（大于文档标注）
  - GET/POST /api/libraries；POST /api/libraries/{id}/scan（503 storage_unavailable）
  - GET /api/media（分页 page/size≤100/library_id/category_id）；POST /api/media（409 查重）；GET/PUT/DELETE /api/media/{id}（DELETE ?purge_object=true 连带删对象）
  - POST /api/media/{id}/play（预签名直链 {media_id,object_key,size,url,proxy_url,expires_at}）；GET /api/media/{id}/stream（200/206/416/HEAD）
  - GET /api/media/{id}/metadata；POST /api/media/{id}/metadata/refresh（503 tmdb_not_configured）
  - GET/POST /api/categories；DELETE /api/categories/{id}
  - GET/POST /api/transcode/profiles；PUT/DELETE /api/transcode/profiles/{id}（内置禁改 name/type、内置删除 409）
  - POST /api/transcode（201 task_id；404）；GET /api/transcode/{taskId}
  - GET /api/metadata/search（q 必填；未配 key 返回空+configured:false）
  - POST /api/playback/record；GET /api/playback/history
  - POST /api/feedback
  - 其他路径 404；其他方法 405（无 501）
- 客户端实际消费（Rust auth.rs 等）：/api/discover、/api/health、/api/auth/pair(/bind|/{id})、/api/media、/api/media/{id}/play、/api/playback/record、/api/categories、/api/transcode(+/{id})

## 5. MyBatis
- MyBatisFactory：PooledDataSource(maxActive 10/maxIdle 5/ping SELECT 1)→Flyway migrate(locations=classpath:db/migration、baselineOnMigrate、10 次×6s 重试)→读 mybatis-config.xml（异常退化空 Configuration）→Environment("hermitix", JdbcTransactionFactory)→mapUnderscoreToCamelCase→addMapper×7→build
- mybatis-config.xml：cacheEnabled、REUSE、logImpl=SLF4J；mapper 一律代码注册并附"勿在 XML 重复注册"警告
- XML mapper 仅 1 个：TranscodeProfileMapper.xml；其余 6 个注解 SQL
- 实体↔表：MediaItem→media_item、MediaLibrary→media_library、MediaMetadata→media_metadata(item_id 主键)、Category→category、PlaybackRecord→playback_record、TranscodeTask→transcode_task、TranscodeProfile→transcode_profile、User→sys_user、RememberToken→sys_remember_token

## 6. Flyway
- classpath:db/migration；schema=hermitix_media（库由 compose MYSQL_DATABASE 创建）
- V1 建 6 表+4 默认分类（电影/电视剧/动漫/纪录片）；V2 索引；V3 category_id+object_key 唯一键+playback(user_id,item_id) 唯一键；V4 transcode_profile+8 内置 profile 种子；V5 sys_user+sys_remember_token；V6 删 2 个冗余索引
- 表清单共 9 张：media_library、media_item、media_metadata、category、transcode_task、playback_record、transcode_profile、sys_user、sys_remember_token

## 7. 外部组件
- AWS S3 SDK：endpointOverride+pathStyle；S3Presigner 单独用 s3.public-endpoint（缺省回落 endpoint，预签名把端点写进签名故必须客户端可达）；bucket=s3.bucket；启动 ensureBucket（headBucket 404→create，不可用仅告警）；能力 presignGet/openRange/head/size/listKeys/delete/upload；key 规则：媒体对象键=media_item.object_key（MediaKey 认 16 种视频后缀，忽略 transcode/thumbs/thumbnail/temp/tmp/.ds_store 段与 transcode/ 前缀）；转码产物=transcode/{itemId}/{profile}/（adaptive 组产 master.m3u8）；默认扫描前缀 videos/
- Jedis：pair:{pairId}=pending(EXPIRE 默认 60s 下限 5s)、pair:result:{pairId}=token、token:{accessToken}=userId(EXPIRE 7 天)、ratelimit:{bucket}:{分钟窗口}(INCR+EXPIRE 65s)；启动 waitReady 10 次×3s（失败拒启）
- spring-security-crypto BCryptPasswordEncoder(12)：登录匹配/注册哈希/RememberToken validator；jcl-over-slf4j 必携（否则启动 NoClassDefFoundError）
- slf4j：2.0.20 统一压过 AWS SDK 传递的 1.7.x；simplelogger.properties：com.bb_docs.hermitix.media=debug、io.netty=warn

## 8. 配置与容器
- application.properties 59 行，键可被同名环境变量覆盖（如 db.url→DB_URL）：server.port=8080、ioThreads=8；db.url 默认 localhost/hermitix_media（useUnicode/utf8/Asia-Shanghai/rewriteBatchedStatements/sslMode=PREFERRED/allowPublicKeyRetrieval）；pool 10/5、ping 60s；redis host/port；auth.required=true；scan.max-objects=2000；s3.endpoint=http://localhost:9000、public-endpoint 空、bucket hermitix-media、path-style=true、presign-ttl=900、video-prefix=videos/；transcode.workers=2、ffmpeg、workdir=/tmp/hermitix-transcode（**2026-11-29 硬规则后作废：禁写 C 盘临时目录；现行默认=data/transcode 见后端 application.yml+MediaPluginConfig.java**）；tmdb.api-key 空；discovery.enabled=true、service-name=hermitix-media、type=_hermitix-media._tcp.local.
- Dockerfile（多阶段）：maven:3.9-eclipse-temurin-25 构建 → eclipse-temurin:25-jre 运行；EXPOSE 8080
- compose（3.8）：rustfs(9000/9001，minioadmin)、mysql:8.0（native_password、utf8mb4_unicode_ci、healthcheck、start_period 20s）、redis:7、server（build ../server；DB_URL/REDIS_HOST/S3_ENDPOINT=http://rustfs:9000/S3_ACCESS/SECRET/BUCKET/TMDB_API_KEY/HERMIT_MDNS_ENABLED；depends_on rustfs service_started、mysql/redis service_healthy）；volumes rustfs_data/mysql_data；**无资源限制**

## 9. 测试
- src/test 5 类全绿 28 tests（2026-11-18）：AppConfigTest(6)/AuthGuardTest(6)/RangeSpecTest(10)/JsonEntitySerializationTest(2)/MediaKeyTest(4)
- 脚本侧人工验证：接口测试.sh、接口核对.ps1、压测脚本.sh/区间压测.ps1、全链验证.ps1、网页实测.js；target/idx-tools 留有 gate1-8 SQL 与驱动产物

## 10. 疑点清单（全部进入 04 §4）
1. mysql 26.10.0 **非笔误**：本机 D:\SoftWare\apache-maven\repository 有 8.4.0/9.7.0/26.10.0 三版且 surefire classpath 实际解析 26.10.0、构建成功过；驱动类 com.mysql.cj.jdbc.Driver 与 URL 参数均为 8.x+ 特性。真实风险：AppConfig.dbUrl() 代码默认仅 useSSL=false&serverTimezone（缺 sslMode/allowPublicKeyRetrieval），26.x 默认 sslMode=REQUIRED，类路径缺 application.properties 时对未开 SSL 的 MySQL 握手失败
2. UserMapper/RememberTokenMapper 未注册（addMapper 仅 7 个）→ getMapper 抛 BindingException → 账密注册/登录/login_remember/refresh/logout/auto_login 运行期 500
3. 登录态断裂：AuthService.issueAccessToken 返回随机 UUID 但不写 Redis，revokeAccessToken 空实现；TokenService.valid 只查 Redis → 账密链登录态无法通过 authorize()（业务接口 401），仅扫码 bind 的 token 有效；与接口规范"7 天 access_token"存在功能落差
4. 免鉴权范围大于文档：AuthGuard.isPublic 对 segs[1]=="auth" 整组放行
5. 内置 profile 三套数据不一致：V4 种子 8 个 = TranscodeProfileService.defaultProfiles() 8 个 ≠ TranscodeProfiles.defaults() 5 个；后者无调用点（死代码）
6. compose HERMIT_MDNS_ENABLED 无效（代码求 DISCOVERY_ENABLED）；未设 S3_PUBLIC_ENDPOINT → 预签名直链指向 http://rustfs:9000 客户端不可达；compose 无资源限制
7. 接口规范.md 列 501 但实现从不返回（405/404 兜底）
8. target 内构建产物路径仍为 D:\workspace\hermitix-media（迁入前历史）
9. AuthService 两处"实际项目建议"注释=功能性待办

## 与 lobby 服务端差异（坐标/版本/栈/形态）
- 坐标：com.bb_docs:hermitix-lobby-server vs com.hermitix:media-server；包 com.bb_docs.hermitix.server vs .media；main HermitixLobbyApplication vs HermitMediaApp；finalName 带版本 vs 固定名
- 版本：Netty 4.1.119 vs 4.1.138；MyBatis 3.5.19 vs 3.6.0；mysql 9.2.0 vs 26.10.0；Jackson 2.19.0 vs 2.20.0+jsr310；jmdns 3.5.12 vs 3.6.5；junit 5.12.2 vs 5.13.4
- 连接池：HikariCP vs PooledDataSource；认证：Argon2+jjwt vs BCrypt+Redis token；迁移：双轨 vs Flyway 活跃
- 能力：lobby 有 WebSocket/同步/抓取/testcontainers+H2；media 独有 S3/Jedis/内置 Web 页/ffmpeg 转码/TMDB
- 路由形态：lobby=Router+Ctx+Middleware+web/*Routes 分层 vs media=HttpRouter if 链+Services 容器
