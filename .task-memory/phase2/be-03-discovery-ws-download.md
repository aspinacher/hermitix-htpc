# be-03 发现 / WebSocket / 下载 三大专题设计（net::{discovery,ws,download}）

> 作者：程不宕（后端服务工程师，fusion-refactor）
> 边界：be-01 定 HTTP 连接配置/重试/熔断；本文件定发现、WS、下载三机制。所有服务端结论附可复核路径。

---

## 1. 服务发现 net::discovery

### 1.1 协议常量（arch-08 裁决③，源码钦定）

```rust
pub const SERVICE_TYPE: &str = "_hermitix._tcp.local.";  // 以服务端 DiscoveryAnnouncement.java:13 为准
```
- 证据：`hermitix-htpc-server/plugins/discovery/.../DiscoveryAnnouncement.java:13`，类注释「合并旧 lobby/media 两个类型」。lobby 旧值 `_hermitix-lobby._tcp.local.`（hermit-client/src/discovery.rs:14）与 media 旧值作废。
- TXT 记录携带 `name / version / api=/api / capabilities`（逗号分隔，默认 `"auth,lobby,media"`，DiscoveryAnnouncement.java:38-48）；SRV 端口取 `advertised-port`（默认 8080，DiscoveryPlugin.java:36-38）。客户端从 TXT 读 capabilities 做能力降级（be-04 §5）。

### 1.2 流程（移植 lobby discovery.rs 291 行为基底）

```
启动/用户触发「刷新」:
  discover_auto(mdns_ms=1500, tcp_ms=3000)
  ├─ mdns: ServiceDaemon::browse(SERVICE_TYPE) → recv_deadline 收到 ServiceResolved
  │    → DiscoveredServer{host,port,name,addresses,base_url}（去重 host+port，原逻辑保留）
  ├─ 空 → TCP 兜底：local_ipv4() 取本机 IPv4 → /24 254 主机 × [8082,8080]
  │    400ms 超时 + 线程分片（8 线程，原 div_ceil(32) 逻辑）→ GET /healthz 匹配服务标记
  └─ 两者皆空 → 手动输入地址兜底（设置页；config.server_url 已有该字段）
缓存/冷却（原样移植）：结果缓存 30s / 空结果冷却 5s（discovery.rs:17-19），防风暴。
```

**必须修正的一处**：旧 `looks_like_hermitix_lobby` 要求 body 同时含 `"service"` 与 `hermitix-lobby-server`（discovery.rs:35-37），而统一服务端 `/healthz` 实测返回 `{"status":"UP","service":"hermitix-lobby"}`（LobbyEndpoints.java:109-114）——旧匹配器对新服务端**恒 false**，TCP 兜底整体失效。新匹配器：

```rust
pub fn looks_like_hermitix(body: &str) -> bool {
    body.contains("\"service\"") &&
    (body.contains("hermitix-lobby") || body.contains("hermitix-media")
     || body.contains("hermitix-htpc") || body.contains("hermitix-music")
     || body.contains("hermitix-book"))
}
```
旧 health-plugin 的 `/health`（{status,readiness,liveness,plugins,checks}，HealthHandler.java:37-49）与 media 的 `/api/health`（{status:"ok",service:"hermitix-media"}，MediaEndpoints.java:142-148）同样纳入匹配集，探测顺序 `/healthz` → `/api/health`。

### 1.3 生命周期与事件

- `ServiceChanged` 事件：mDNS 实例增删 → `DomainEvent::ServiceChanged`（core::events 新增变体，走 ADR-005 修订流程）→ UiShell 刷新「服务端地址」指示器；**不自动切换**已连接的 base_url（用户正在播放时切地址=事故），仅在设置页提示「发现新服务端」。
- 局域网切换（WiFi→热点）重发现：`netlink` 无跨平台轻量方案，采用**双通道兜底**：① 接口地址变化探测（每 5s 比对 local_ipv4()，代价为零 IO）；② 心跳/任一请求网络错误 → 主动 invalidate 发现缓存并重发现一次（接 be-01 §3.5 降级链：原 base 失败 → discovery 重解析 → 候选 base 列表逐个试）。
- mDNS 完全不可用（AP 隔离）→ 设置页手动地址 + HERMIT_SERVER 环境变量 + config.server_url，三级兜底（沿袭 media cli.rs:49-68 顺序：本地缓存 → 发现 → HERMIT_SERVER）。

### 1.4 测试（连同 lobby 6 个单测整体搬入）

`service_type_matches_publisher`（断言新值）/ `healthz_feature_match`（改用新匹配器）/ `base_url_prefers_ipv4` / `cache_constants_sane` / `cached_browse_does_not_storm`（冷启动零流量）/ `tcp_scan_finds_local_listener` / `tcp_probe_skips_foreign_service`——原文件 discovery.rs:217-290 七个测试逐个改断言值即可，**冷启动零流量单测是 PQ1「discovery 冷启动零流量」验收项**。

---

## 2. WebSocket 长连接 net::ws

### 2.1 服务端事实（实测）

- 端点 `WS /ws/sync`（lobby-contract-baseline.txt:41；LobbyEndpoints.java:104）。
- 握手鉴权：**query `?token=<access>`**（server-api/.../WsSession.java:8 注释「握手时携带的鉴权 token（query ?token=）」，LobbyWsHandler.onOpen:350-365 校验失败即 close）。
- 应用层协议：文本帧；`"ping"` → `"pong"`（大小写不敏感，LobbyWsHandler.onMessage:369-373）；其余文本按 user_id 定向广播（**当前为透传 relay，无结构化事件 schema**）。
- 旧 lobby 客户端反例（hermit-sync/lib.rs:186-203）：**握手不带 token** + 失败 3s 固定重试——对统一服务端会被立即 close 并陷入无限重试风暴，必须重写。

### 2.2 客户端设计

```
连接：ws://{host}:{port}/ws/sync?token={access snapshot}
心跳：每 30s 发 "ping"；60s 未收到任何帧 → 主动断开重连（指数退避 1s→2→4…封顶 60s，±20% jitter）
重连：auth token 过期（握手被 close/HTTP 401）→ 先走 be-01 §3.3 单飞续期再重连；退避期间暂停拉取同步等下游动作
断线域状态恢复：重连成功后（a）补一次 GET /api/sync/pull（按 cursor）；（b）重发本地 outbox（hermit-sync 已有补传机制，保留）
```
- 通信原语：**async-channel unbounded + DomainEvent 桥接优先，无消息交叉**：ws 事件（连接状态、广播帧）→ `WsEvent`；跨模块广播一律转 `DomainEvent`（core::events）+ net 内部 `broadcast::Sender<ws::Event>`（四通道中「WsClient 事件通道」= `tokio::sync::broadcast<ws::Event>`，arch-02 §2.4）。**ws 帧内容不直接进 UiMsg**——域逻辑层订阅 ws::Event，自行转 UiMsg。
- 订阅模型：按 profile 粒度一份连接（token 即 Profile 身份）；不建第二连接。ws::Event 当前形状：`Connected / Disconnected{reason} / Text(Value)`（relay 透传保 Json::Value，**结构化事件 schema 是服务端缺口，见待确认**）。
- 弱网指标（丢包 30%、RTT 2s 模拟下）：60s 内完成重连 ≥ 3 次不流失本地 outbox；ping 超时判定 ≤ 90s；重连成功后 10s 内补齐 pull。丢包不追求「帧不丢」——同步语义以 cursor 拉取为准，WS 仅作触发信号（旧 lobby 也是这个语义：lib.rs:192-195 只发 Trigger）。

### 2.3 依赖缺口【S2 门禁】

workspace.dependencies（hermitix-htpc/Cargo.toml:26-57）**没有 WS 客户端库**（tungstenite 在 lobby 自己的 Cargo.toml）。两个选项：① `reqwest 0.12 websocket feature`（需核实锁定版本是否已稳定提供，arch-05 声称「新增依赖：无」）；② 引入 `tokio-tungstenite` 并修订 arch-05「新增：无」口径。二选一在 S2 动工前由架构师裁决，**在此之前 net::ws 只有接口骨架**。

---

## 3. 统一下载器 net::download（arch-08 裁决④：全域唯一实现）

### 3.1 素材真相（纠偏）

- arch-04「素材取 hermit-sync downloader 1,469 行改造」与实测不符：`hermit-sync/src/downloader.rs` **实测 91 行**（ whole-file 读进内存 `Vec::with_capacity(total)` + sha256 校验 + AtomicBool 取消 + 进度回调，downloader.rs:29-61），hermit-sync/src 合计 1,557 行。**可复用的是校验/取消/进度三件套与调用点模式；分片/断点/限速/暂停全部新写**（CORE-03 的 1469 行口径按实测修订为 ~90 行可搬）。
- 现存调用点（改调 net::download）：`备份/旧项目-20261127/hermitix-lobby/apps/desktop/src/main.rs:666,1811`（`download_and_verify_auth`，lobby 包/更新包下载）。裁决：hermitix-lobby 不得保留第二套下载引擎（arch-08 §8.4）。

### 3.2 设计

```rust
pub struct DownloadTask {
    id, url, dest_dir, file_name,
    expected_sha256: Option<String>,   // 来自 /api/catalog/download/{releaseId} 的 sha256 字段
    priority: DownloadPriority,        // User → Background（后者过 DomainLimiter::Background + IoPriorityGuard::low）
    auth: DownloadAuth,                // None(presign 直链) | Bearer(取 TokenStore 快照)
}
pub enum DownloadState { Pending, Running, Paused, Verifying, Done, Failed(String), Cancelled }
```
- **断点续传**：`<name>.part` + `<name>.part.meta`（已接收字节数/段完成位图/etag）；Range `bytes={start}-` 逐块追加；服务端 Range 支持现状：media stream 全语法（RangeSpec.java 解析 200/206/416/HEAD，MediaEndpoints.java:409+）、presign 直链由 rustfs 承担（200/206 常规支持）、lobby catalog 的 url 为制品外链（【待确认外链是否支持 Range，不支持则降级为整文件重下】）。
- **并发**：≤4 并发分段 × 8MB/段；小文件（<8MB 或服务端无 Range）自动单流；单任务并发上限由 DomainLimiter::Background（见 be-01 §3.7）总闸。
- **校验**：完成后全量 sha256（素材逻辑）；失败即作废重下（最多 2 次，退避同 be-01 §3.5 交互读）。
- **限速**：全局 TokenBucket（默认不限/可配），Background 优先级默认限 4MB/s——与 Phase 2 BackgroundOrchestrator 限速同源（arch-02 §2.7）。
- **暂停/恢复/取消**：`Pause` 落盘 meta 后中止在飞请求；`Resume` 读 meta 续传；`Cancel` 删 .part（保留旧 AtomicBool 语义移植为任务句柄）。
- **进度事件**：`async-channel::Sender<DownloadProgress>`（每 500ms 或 1% 变化节流）→ 域逻辑层转 UiMsg；完成/失败 → NotificationCenter（COM-05）;headless 模式走 tracing 事件 + 退出码。
- **边下边播与 mpv 的边界**：播放路径不经 DownloadEngine——`POST /api/media/{id}/play` 返回 `{url,proxy_url,transcode_available}`（media/api_client.rs:7-17），mpv 直接播 proxy_url/直链，Range/seek 由服务端承担；DownloadEngine 负责「离线预取/更新包/封面/原图落地」。预取落盘文件播放需走本地 file:// 路径，且**预取任务必须可随时取消**（用户改了主意，DiskGuard 类）。

### 3.3 测试与联调

- mockito（arch-06 PQ1 已定）起 Range mock：206 头/断点续传/416/sha256 不符作废四用例；暂停-恢复状态位图用例。
- 本地联调脚本：W0 契约盘点门禁的「真实服务端联调」顺带覆盖（先盘点端点再跑 net 冒烟，见 be-04 §3）。

---

## 4. 多服务端排序与选择策略（补充）

- 同一局域网可能同时存在「家庭主机 hermitix-htpc + 个人备用机」两个 `_hermitix._tcp.local.` 实例。排序规则：① Profile 绑定的 last_server 匹配优先（避免 TV 端连错主机）；② capabilities 含当前 Profile 已启用域（be-04 §5）优先；③ 同分按 mDNS 实例名（TXT name）字典序。选错可随时在设置页改，不锁死。
- 已连接实例掉线（浏览不到 + /healthz 探测失败）：不断链、不清 token，仅设置页黄点提示「服务端已离线」；用户主动刷新或请求失败达到 be-01 §3.5 熔断阈值时才重发现。

## 5. WS 事件 schema 缺口（补充）

- 现状：服务端 WS 是**同 user 文本透传 relay**（LobbyWsHandler.onMessage:374-382），没有 typed event。这意味着 lobby 之外的域（media 转码完成、vision 扫描完成）**没有现成推送契约**——客户端 ws::Event 只能表达 `Text(Value)`。
- 客户端对策：① ws::Event 定义保留 `type` 字段扩展点（`WsEvent{type:String, payload:Value}`，未知 type 记日志不抛错）；② 域事件以「拉取兜底」为主语义（转码进度、扫描进度均有 HTTP 轮询端点：`GET /api/transcode/{taskId}`——MediaEndpoints.java:100），WS 仅做提前触发；③ 服务端 typed event schema 列入向服务端的**非阻塞建议清单**（不构成共存期「为新客户端而改」的需求——relay 已够用，typed 是优化）。

## 6. 下载目录与文件规范（补充）

- 根目录：`profiles/<name>/downloads/<domain>/`（lobby 包/更新包、vision 导出、media 预取分域隔离，与 arch-02 §2.6 目录树一致）。
- 中间态：`<file>.part` + `<file>.part.meta`；取消或完成后删 meta；崩溃恢复启动时扫描 `.part` + 无对应 meta → 删（陈旧分片回收，Domain::init 时跑一次，干这活儿的必须是 Background 队列 + IoPriorityGuard::low）。
- 大文件（>2GB，lobby 游戏包常见）禁止整文件读内存（旧 downloader.rs:47 的 Vec::with_capacity 是明确反例），必须流式写盘 64KB 块 + 边写边算 sha256。
- 同名下载按 `id` 建子目录，避免「两个版本同文件名」互踩（minAppVersion 见 /api/catalog/download 响应，LobbyEndpoints.java:429-441）。

## 7. 与域消费方接线清单（补充）

| 消费方 | 用途 | 接入方式 |
|---|---|---|
| hermitix-lobby | 包/更新包下载（原 main.rs:666,1811） | 改调 `net::download::DownloadEngine::submit`，Bearer 走 TokenStore 快照 |
| hermitix-vision | 原图/导出落地（原 api_client.rs:297-314 `download` 整内存） | 改走 DownloadEngine，缩略图小文件可保留单流快路径（<2MB 且无恢复需求） |
| hermitix-media | 预取/离线缓存 | DownloadEngine Background 优先级；播放路径不经它（§3.2 边界） |
| app/更新器 | MSI/AppInstaller 更新包 | DownloadEngine + sha256（现有 download_and_verify_auth 的模式平移） |

以上接线均为「替换调用点」级别，不改域业务逻辑——这也是 arch-08 裁决④「net::download 为全域唯一下载实现」的可执行拆解。
