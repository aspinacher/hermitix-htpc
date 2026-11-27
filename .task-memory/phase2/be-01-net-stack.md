# be-01 网络栈总体设计（hermitix-net）

> 作者：程不宕（后端服务工程师，fusion-refactor）
> 输入：arch-01~08（phase1）、服务端源码实测（hermitix-htpc-server/plugins/*）、三个旧客户端真实代码
> 范围：hermitix-net 的 ApiClient / 错误映射 / 超时重试降级 / headless 复用 / DomainLimiter / 模块映射。
> 不含：认证细节（be-02）、发现/WS/下载细节（be-03）、契约盘点（be-04）。
> 所有服务端结论均给出文件路径，可复核。

---

## 1. 关键实测前提（决定本设计的服务端事实）

| # | 事实 | 证据（可复核路径） |
|---|---|---|
| F1 | 宿主统一信封 `{code,message,data,traceId}`，成功 code="ok"，失败 code=ErrorCode.name() | `hermitix-htpc-server/server-api/src/main/java/com/bb_docs/hermitix/server/api/http/Envelope.java`；ErrorCode.java:5-16 |
| F2 | **media-plugin 绕过信封**：成功=平铺实体（200/201 直出），错误=`{code,message}` 小写下划线码（bad_request/unauthorized/not_found/conflict） | `plugins/media/.../net/MediaReply.java` 类注释「绕过宿主规范信封，与旧 media 服务端逐字节一致」；MediaEndpoints.java:52-55 |
| F3 | vision/lobby/music/book/auth 插件一律走宿主信封 | VisionEndpoints.java:128+（`e.response().json(...)`）；LobbyEndpoints.java:109-114；AuthEndpoints.java:59,77,104 |
| F4 | 鉴权两种形态：Bearer 头（auth.guard）或 `?token=` 查询参数（media 播放器直链兼容） | `plugins/media/.../service/AuthFlow.java:47-63`；类注释「04 §2.1 鉴权头 = Bearer 或 ?token=」 |
| F5 | 401 语义：信封模式 code="UNAUTHORIZED"；平铺模式 HTTP 401 + 平铺错误体 | Envelope.java:13；MediaReply.unauthorized() |
| F6 | 旧 vision 已实现唯一正确的并发 401 单飞续期（RwLock 快照 + Mutex 单飞 + 双重检查） | `备份/旧项目-20261127/hermitix-vision/client/desktop/pc-windows/src/api_client.rs:109-152,200-206,330-336` |
| F7 | 旧 media 信封/HTTP 双轨：`check_status/error_message` 按 HTTP status + `{code,message}` 提 message | `备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/api_client.rs:232-252` |
| F8 | 旧 lobby 是裸 JSON 无信封（旧 standalone 服务器契约），对统一服务端已失效 | `备份/旧项目-20261127/hermitix-lobby/crates/hermit-client/src/lib.rs:31-35,159-200`；详见 be-04 |
| F9 | workspace 已锁 reqwest 0.12（json/rustls-tls/blocking）、tokio full、mdns-sd 3.0、qrencode 0.14、futures 0.3；**无 WS 客户端库** | `hermitix-htpc/Cargo.toml:31-52`（WS 依赖缺口见 be-03 §WS） |
| F10 | 服务端限流：pair 10 次/分/IP、login 20 次/分、register 5 次/分 | `plugins/auth/.../AuthPluginConfig.java:39-42` |

**由此得出的第一条设计铁律：ApiClient 必须支持「双信封模式」**——宿主信封模式（Host）与平铺直出模式（Raw），二者由域配置决定（来自 be-04 契约盘点表），绝不能全局假设一种。旧 media 与旧 vision 各自只实现一种，旧 lobby 是第三种（裸 JSON，迁移后废除）。

---

## 2. 服务与模块结构（hermitix-net）

### 2.1 模块清单与目录

```
crates/hermitix-net/                 # 依赖：仅 core（R3） + 第三方（reqwest/tokio/mdns-sd/...）
├── Cargo.toml
└── src/
    ├── lib.rs            # NetStack 组装（async 版 + headless 版工厂）；re-export
    ├── client.rs         # ApiClient：请求执行器 + 双信封解析 + 401 单飞 + 重试
    ├── error.rs          # NetError（thiserror）+ HermitErrorKind 映射（core 侧枚举，此处只映射）
    ├── limiter.rs        # DomainLimiter 四队列令牌桶
    ├── auth.rs           # AuthManager + TokenStore（详见 be-02）
    ├── discovery.rs      # mDNS + TCP 兜底 + 缓存/冷却（详见 be-03）
    ├── ws.rs             # WsClient（详见 be-03）
    ├── download.rs       # DownloadEngine（全域唯一实现，详见 be-03）
    └── headless.rs       # blocking 客户端薄壳（仅 headless CLI / lobby actor 隔离线程用）
```

| 服务/模块 | 职责 | 依赖 | 技术栈/来源 |
|---|---|---|---|
| client.rs ApiClient | 统一入口 `request/request_stream`：URL 拼装、Bearer/?token= 注入、双信封解析、401 单飞续期+重试一次、超时、限流调用、日志埋点 | core::error, limiter, error.rs | reqwest 0.12 async；资产：vision api_client.rs 847 行整体打薄重组 + media check_status/error_message |
| error.rs | reqwest/serde/HTTP/信封码 → NetError → HermitErrorKind 一对一映射表 | core | 资产：vision 字符串错误改造 + lobby hermit-client lib.rs:74-86 map_err 结构化映射 |
| limiter.rs | 四队列令牌桶（前台/后台/心跳/认证），每队列独立 QPS + 单在飞上限 | 无（tokio 原生） | 新写（三客户端均无限流，纯新增） |
| auth.rs | 登录/pair/refresh/logout/设备会话；tokens.json 0600 | core::events（DomainEvent）、core::profile | 资产：vision auth.rs 48 行 + media auth.rs 97 行 + lobby 设备管理迁移 |
| discovery.rs | mDNS 浏览 + TCP /healthz 兜底 + 30s 缓存/5s 冷却 | 无（mdns-sd 同步 API + std::net） | 资产：lobby discovery.rs 291 行整体移植 |
| ws.rs | 订阅、ping/pong、指数退避重连、事件广播 channel | auth（握手 token） | 新写（旧 lobby tungstenite 91 行循环为反面素材） |
| download.rs | 分片/断点续传/限速/暂停恢复/sha256 校验 | error, limiter | 素材：hermit-sync downloader.rs 91 行（sha256/取消/进度）；分片续传为新写 |
| headless.rs | blocking ApiClient：同一契约配置、同一信封纯函数、复用 auth/download 任务模型 | client 的纯函数部分 | 新写薄壳（reqwest blocking feature 已锁） |

### 2.2 依赖方向（R1~R6 合规）

- hermitix-net → hermitix-core（只此一个 path 依赖）+ 第三方。
- 域 crate（media/vision/music/book/lobby）→ net 只调 ApiClient 门面（client.rs 暴露的类型），**禁止**直接 import reqwest（xtask conflicts grep 门禁：域 crate 出现 `reqwest`/`mdns_sd`/`tungstenite` 即失败，参照 arch-06「net/cache/core 出现 use gtk 即失败」同款规则加白名单）。
- net 内模块依赖：client → error/limiter/auth；ws/download → auth（token 注入）与 limiter（带宽/并发）；discovery 独立（零内部依赖，保持 lobby 版的可单测性）。

---

## 3. ApiClient 详细设计

### 3.1 类型骨架（伪代码）

```rust
// client.rs
pub struct ApiClient {
    cfg: Arc<ClientConfig>,       // base_url, response_shape, 超时集, 重试策略, 限流队列
    http: reqwest::Client,        // async 默认 client
    tokens: Arc<TokenStore>,      // 见 be-02；未登录时为空
    limiter: Arc<DomainLimiter>,
    breaker: CircuitBreaker,      // 每 (base_url, path-prefix) 一记：连续失败→熔断窗
}

pub struct ClientConfig {
    pub base_url: String,
    pub shape: ResponseShape,     // Host | Raw —— 取自 be-04 契约盘点表 per 域
    pub connect_timeout: Duration,// 默认 5s（旧实现 30s 总超时过大，登录首屏体验差）
    pub read_timeout: Duration,   // 默认 30s（vision api_client.rs:131 自审口径）
    pub total_timeout: Duration,  // 默认 40s（> read + 余量；流式接口禁用）
    pub retry: RetryPolicy { get: (2 次, 退避 200ms×2^n cap 2s), write: (仅 401 续期重试 1 次) },
}

pub enum ResponseShape { Host, Raw } // Bare 不实现：旧 lobby 裸 JSON 迁移后废除（be-04 §4）

pub struct RequestOpts<'a> {
    pub method: Method, pub path: &'a str, pub body: Option<serde_json::Value>,
    pub auth: AuthMode,            // Bearer | QueryToken | None（公开端点）
    pub idempotency_key: Option<String>,
    pub stream: bool,              // true → 不套 total_timeout，交给调用方读超时
    pub limiter_queue: Queue,      // Interactive | Background | Heartbeat | Auth
}
```

### 3.2 双信封解析（核心，纯函数，async/blocking 共用）

```rust
/// 解析统一化：先 HTTP status，后信封 code。返回 Ok(data) / Err(NetError::Api{code,message})
pub fn parse_response(shape: ResponseShape, status: u16, body: &[u8])
    -> Result<serde_json::Value, ApiError>
{
    // 1) 流式/原始端点：2xx 直接给字节（media stream 206、presign 直链由 download.rs 处理）
    // 2) Raw 模式（media 域）：2xx → body 即实体（平铺）；非 2xx → {code,message} 小写码
    match status {
        200..=299 => match shape {
            Raw => Ok(serde_json::from_slice(body).unwrap_or(Value::Null)), // 平铺实体
            Host => {                                          // 宿主信封：{code,message,data,traceId}
                let env: Envelope = serde_json::from_slice(body)?;
                if env.code == "ok" { Ok(env.data.unwrap_or(Null)) }
                else { Err(ApiError::from_host_code(env.code, env.message)) }
            }
        },
        401 => Err(ApiError::unauthorized()),   // 两模式共用：Raw 也可从 body 补 message
        _ => match shape {
            Raw => { let e: RawError = ...; Err(ApiError::from_raw_code(e.code, e.message)) }
            Host => Err(ApiError::from_host_code(...)),
        },
    }
}
```

要点：
- **401 识别双路**：Raw 模式看 HTTP 401（旧 media 全部走这条）；Host 模式看 `code=="UNAUTHORIZED"`（旧 vision 全部走这条）。两条都进同一续期流程。
- Host 模式错误码为大写枚举（`UNAUTHORIZED/RATE_LIMITED/...`），Raw 模式为小写下划线（`bad_request/unauthorized/...`）——映射表同时收编两套（§3.4）。
- `traceId` 必须进日志字段（错误时可回溯服务端日志），不向上抛。

### 3.3 401 单飞续期（移植 vision api_client.rs:109-152）

```rust
async fn ensure_token_fresh(&self, stale_snapshot: &str) -> Result<bool, NetError> {
    let _guard = self.refresh_mutex.lock().await;          // 单飞：并发 401 串行化
    if self.tokens.access_snapshot().await != *stale_snapshot { return Ok(true); } // 双重检查：他人已续期
    let refresh = self.tokens.refresh_snapshot().await;
    if refresh.is_empty() { return Ok(false); }            // 无 refresh → 强制登出路径
    match auth::refresh_session(&self.cfg.base_url, &refresh).await {  // 轮换式：旧 refresh 即时失效
        Ok(pair) => { self.tokens.rotate(pair).await?; Ok(true) }     // rotate = 内存 + tokens.json 原子落盘
        Err(_) => Ok(false),
    }
}
```

- 续期失败 → `DomainEvent::LogoutRequired` 广播（be-02）+ `Err(NetError::SessionExpired)`。
- 轮换式并发互踩是旧 vision 踩过的坑（注释原文「后者持已轮换令牌被拒→误强制登出」），**不得退化为「无锁并行刷新」**。
- 旧 vision 用 `tokio::runtime::Builder::new_current_thread()` 临时建 runtime 跑续期（api_client.rs:154-159）——统一后删：ApiClient 本身就在 tokio 运行时内，直接 await（headless 模式下在 spawn_blocking 内，改用 blocking 版 refresh，见 §3.6）。

### 3.4 错误码 → HermitErrorKind 映射表

`HermitErrorKind` 定义在 hermitix-core（S1 交付）；net 只做映射，**不搬 lobby 的 HermitError 枚举**（arch-04 S1 铁律）。

| 服务端 code（两套命名） | HTTP | HermitErrorKind | UI 行为 | 出处 |
|---|---|---|---|---|
| `UNAUTHORIZED` / `unauthorized` | 401 | `SessionExpired` | 触发续期；失败→登出广播 | Envelope.java:6；MediaReply.java:52 |
| `FORBIDDEN` / 403 | 403 | `Forbidden` | 「无权限」提示，不重试 | lobby map_err:77 |
| `NOT_FOUND` / `not_found` | 404 | `NotFound` | 资源消失提示 | ErrorCode.java:8 |
| `CONFLICT` / `conflict` | 409 | `Conflict` | 刷新后重试/冲突中心（lobby 域） | lobby map_err:79；LobbySyncService |
| `GONE` | 410 | `Expired` | **pair 过期**→重新创建配对（be-02） | AuthServiceImpl.pollPair 410 |
| `RANGE_NOT_SATISFIABLE` | 416 | `RangeNotSatisfiable` | 下载重算偏移 | RangeSpec.java 注释 |
| `RATE_LIMITED` | 429 | `RateLimited{retry_after}` | 指数退避，读 Retry-After 头 | lobby map_err:80 |
| `VALIDATION` / `BAD_REQUEST` / `bad_request` | 422/400 | `Validation` | 表单级错误，带服务端 message | ErrorCode.java:5,13 |
| `EXTERNAL` | 502 | `Upstream` | 外部依赖（刮削/Steam 代理）失败提示 | ErrorCode.java:15 |
| `INTERNAL` | 500 | `Internal` | 通用错误 + traceId 上报 | ErrorCode.java:16 |
| —（无 status） | — | `Unreachable` | 「无法连接服务端：请检查地址/服务端是否启动」 | media auth.rs:77-83 文案平移 |
| —（超时） | — | `Timeout` | 「连接超时：请检查网络后重试」 | media auth.rs:79-80 文案平移 |
| —（响应非 JSON） | — | `Malformed` | 「响应解析失败」+ 原文截断 200 字 | vision api_client.rs:99,198 |

### 3.5 超时 / 重试 / 降级策略（按调用类别，禁止裸调用）

| 调用类别 | 超时 | 重试 | 退避 | 熔断/降级 |
|---|---|---|---|---|
| 交互读（列表/详情/搜索） | connect 5s + read 30s + total 40s | 0 次（UI 有刷新按钮） | — | 连续 5 次失败→30s 熔断→返回本地缓存快照（cache 层） |
| 交互写（创建/改名/删除） | 同上 | **0 次**（非幂等；401 续期重试除外——401=服务端未执行，vision api_client.rs:331 注释为据） | — | 同上 |
| 认证（login/pair/refresh） | connect 5s + read 15s（auth 队列） | login 0 次；refresh 1 次（网络错） | 300ms | pair 429 → 按 `pairRateLimitPerMinute` 退避，不自动重试风暴 |
| 播放心跳 `POST /api/playback/record` | connect 5s + read 10s | 2 次 | 500ms×2^n cap 4s | 失败只降级为「本地留存，下次播放补报」，**不弹错误框打断播放** |
| 流式/播放/大下载 | 无 total（stream=true）；read 60s 空闲 | 由 download.ws 内部策略接管 | — | 见 be-03 |
| 发现/healthz 探测 | connect 400ms + read 400ms | 0 | — | 见 be-03 |

补充规则：
- 所有 reqwest 调用经 `limiter.acquire(queue)` 后执行；heartbeat 队列允许 1 次单在飞（防止退出时补报堆积）。
- 所有失败路径记 `tracing::warn`，字段：`trace_id / method / path / status / elapsed_ms / queue`。
- **禁止**旧 vision 的「每次方法内部 new Client」（auth.rs:8、api_client.rs:131）——Client 在 NetStack 启动时建一次复用（连接池 + rustls 配置复用，也是启动耗时项）。media 的 `Client::new()` 无超时（api_client.rs:38）为反例，禁止沿用。

### 3.6 headless CLI 复用

- `NetStack::new_headless(profile) -> HeadlessNet`：返回 blocking ApiClient + 同一 auth/download/limiter。
- 复用边界：**契约配置、信封解析纯函数（§3.2）、错误映射表（§3.4）、TokenStore、DownloadEngine 任务模型 100% 共用**；只有 IO 层双实现（async reqwest vs blocking reqwest，blocking feature 已锁但只在 headless/lobby actor 线程内使用，arch-05）。
- headless 入口的既有范式沿袭 media cli.rs（D:/workspace/hermitix-htpc/备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/cli.rs:49-68）：本地缓存 → 发现 → HERMIT_SERVER → 手动地址。
- `spawn_blocking` 隔离：blocking client 的内部 runtime 不得跨 await 边界存活（旧 lobby SyncEngine lib.rs:96-104 的同款注释为证）。

### 3.7 DomainLimiter 四队列

arch-02 §2.1 只写「DomainLimiter 四队列」未给口径。设计定为**按优先级四桶**（若架构侧要按域切分，属配置项切换，结构不变）：

| 队列 | 预算 | 单在飞上限 | 消费者 |
|---|---|---|---|
| Interactive | 20 QPS | 8 | UI 直接触发的列表/详情/搜索/写操作 |
| Background | 5 QPS | 2 | 域后台任务（扫库/刮削/预取），且必须叠 `IoPriorityGuard::low()`（arch-02 §2.3） |
| Heartbeat | 10 QPS | 1 | 播放心跳、WS 重连探测 |
| Auth | 5 QPS | 1（互斥） | login/pair/refresh/logout——串行化天然保护轮换式 refresh |

实现：每队列 `tokio::sync::Semaphore`（在飞）+ 令牌桶（QPS，`tokio::time::interval` 补桶或手写 leaky bucket，不引外部 crate）。`acquire(queue, timeout)`：500ms 拿不到 → 直接返回 `NetError::Busy`，UI 走防抖而非排队堆积（与「前台永不卡顿」指标对齐）。配额口径【待确认：与 arch-06 PQ1 mockito 限流测试用例的期望值对齐一次】。

---

## 4. 与既有资产/目标的映射

| 旧实现 | 去向 | 处置 |
|---|---|---|
| vision api_client.rs 847 行 | client.rs + 各域 api 门面 | 信封/401/双检/URL 编码函数整体进 client.rs；各 API 方法拆到域 crate（crate 内子模块合法，arch-02 §2.2-5） |
| media api_client.rs check_status/error_message（232-252） | client.rs Raw 模式解析 | 函数逻辑内联进 parse_response；`urlencode` 单测 3 例随搬（api_client.rs:268-284） |
| media auth.rs 97 行 | auth.rs pair 三态 + login | 2026-11-20 信封修正结论（data.access）保留；`no_proxy` 设置保留（内网直连，防系统代理劫持） |
| lobby hermit-client lib.rs map_err:74-86 | error.rs 映射表 | 只搬映射结构，裸 JSON wire 类型废除（be-04） |
| lobby AuthClient 15s 超时（lib.rs:69） | client.rs auth 队列 read 15s | 对齐 |

---

## 5. 风险与待确认

1. 【待确认】reqwest 0.12 流式读取需 `read_timeout`（该 builder 方法 0.12.x 引入时间点）——S2 动工时以实际锁定版本为准；不可用则用 `tokio::time::timeout` 包 `bytes_stream`。
2. 【待确认】DomainLimiter 四队列口径（优先级 vs 按域）需与 arch-02 原作者确认一次。
3. 【待确认】`?token=` 查询鉴权会把 JWT 落入 mpv 命令行/进程表/referer——共存期契约冻结不能改服务端，客户端优先 Bearer，仅 mpv 等无法带头场景用 `?token=`，且 token 用短 TTL 的单独签发路径【待确认服务端是否支持 scoped token，当前复用主 access】。
4. 【风险】media 平铺模式 + Raw 错误码小写：盘点表若漏标某端点为 Host，将出现「code!="ok" 全量误判」——be-04 盘点表是 S2 动工前置门禁的原因即此。