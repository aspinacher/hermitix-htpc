# be-04 契约对齐（客户端-服务端契约盘点 / 差异 / 降级 / 版本兼容）

> 作者：程不宕（后端服务工程师，fusion-refactor）
> 落实 arch-08 裁决①：API 契约以服务端实测契约为唯一基线；docs 54 端点降级参考稿；W0 插入 S1.5 契约盘点门禁。
> 所有结论附可复核路径；本文件是 S2 net 动工的前置门禁说明书。

---

## 1. 统一信封解析与错误分类（双信封映射）

解析引擎见 be-01 §3.2（Host 宿主信封 / Raw 平铺双模式，按域配置）。落到用户文案的三分类：

| 分类 | HermitErrorKind | 触发 | 用户文案（i18n 键） | 行为 |
|---|---|---|---|---|
| 网络类 | Unreachable / Timeout / Malformed | 连接失败 / 超时 / 非 JSON | 「无法连接服务端：请检查地址是否正确、服务端是否已启动」「连接超时：请检查网络后重试」「响应解析失败」 | 瞬时提示 + 重试按钮；不断线 |
| 业务类 | Validation / NotFound / Conflict / Gone / RangeNotSatisfiable / Internal / Upstream | 4xx+5xx 信封码 | 优先透传服务端 message；缺失时按 kind 兜底 | Validation→表单级；Conflict→lobby 冲突中心；Gone→配对过期重建（be-02 §2.3） |
| 鉴权类 | SessionExpired / Forbidden / RateLimited | 401 / 403 / 429 | 「会话已过期，请重新登录」「权限不足」「操作过于频繁，请稍后再试」 | SessionExpired 走 be-01 §3.3 单飞续期 → 失败 → DomainEvent::LogoutRequired 广播 |

两条硬规则：① Raw 域（media）错误体是 `{code,message}` 小写码（MediaReply.java:47-63），Host 域是大写（Envelope.java:13），映射表同时收编两套（be-01 §3.4）；② 所有错误日志必带服务端 `traceId`（Host 模式），供回溯服务端。

## 2. 契约盘点方法与 W0 门禁（S1.5）

**盘点范围（实测路由总数，不是 docs 口径）**：media 45 + lobby 41 + vision 46 + auth 16 + music 14 + book 5 ≈ 167 条插件路由（各 *Endpoints.java 的 register() 块），docs 54 端点只是其中子集且大量不符。

**定位方法（每条端点一行证据）**：`grep -n "router\.\(get\|post\|put\|delete\|ws\)" plugins/<域>/src/main/java/**/ *Endpoints.java` → 记录 路径/方法/handler 名/响应形态（`e.response().json`=Host；`MediaReply`=Raw）/鉴权（guard=Bearer/?token=/公开）/字段名（从 handler 或 openapi schema）。

**盘点表列**：端点 | 方法 | 域 | 响应形态 | 实体命名风格 | 错误码集 | 鉴权 | 分页语义 | 服务端 file:line | 旧客户端消费点 file:line | 差异编号 | 状态。
**沉淀产物**：`contracts/inventory/<域>.md` + 快照 JSON（`contracts/snapshots/<域>-v1.json`，按端点存 request/response 样本），mockito 契约测试回归比对（arch-06 PQ1）。
**门禁**：准入=S0 骨架绿 + contracts/ 置为只读基线资产 + 三旧客户端 net 调用点枚举完成；准出=首批 media+lobby+auth 102 行全部有 file:line 证据 + 快照入库 + mockito 4 用例（双信封/401 续期/限流/416）绿 + xtask conflicts 零违规。**未准出，S2 net 不动工。**

## 3. 重点域字段级差异清单（盘点发现的既有差异，逐条给适配）

| # | 域 | 旧客户端假设 | 服务端实测 | 适配方案 |
|---|---|---|---|---|
| M1 | media | 全域统一信封（docs） | media-plugin 平铺直出，错误 `{code,message}` 小写 | ApiClient Raw 模式（be-01 §3.2）；media 域实体解析读顶层（旧 library.rs:308-320 读 items/total 即此模式） |
| M2 | media 清单分页 | — | `?page=&size=&library_id=&category_id=`，响应 `{page,size,total,items}`；选父分类=子树 | 旧客户端已一致（library.rs:298-303）；docs 若写 limit/offset 作废；客户端注意子树语义 |
| M3 | media 播放 | `POST /api/media/{id}/play` → `{url,proxy_url,expires_at,transcode_available}` | 一致 | 维持；mpv 无法带 Bearer → proxy_url 拼 `?token=`（AuthFlow.java:51-63），仅此场景用 |
| M4 | media 续播 | record 请求 `media_id/position_seconds`（snake） | 兼容 `media_id/item_id`（MediaEndpoints.java:741-748）；history 实体 camelCase（itemId） | 同域两种命名并存，客户端两处分别对齐（旧客户端现况正确） |
| M5 | vision | docs 复数 `/api/vision/photos/{id}`、captions/slideshow-config 端点 | 单数 `/api/vision/photo/{id}`；无 captions/slideshow-config 端点（全部 HTTP，无 WS） | 按 VisionEndpoints.java:64-118 路由表重写域 api 门面；WS 帧协议条目整体作废 |
| M6 | lobby sync push | 读 `{accepted,conflicts,nextCursor}`（旧 openapi.json PushResponse） | `{applied,rejected,rejects}`（LobbyEndpoints.java:171-184） | 改读新字段；conflict 语义经 rejects 明细保留 |
| M7 | lobby sync pull | `{changes,nextCursor,hasMore}` | `{entities,cursor}`，参数 `?cursor=&limit=`（默认 200） | 改读；hasMore 以 cursor 是否进位判定 |
| M8 | lobby auth | 体发 `refreshToken`/`deviceName`，响应裸 JSON `{user,tokenPair}` | 体读 `refresh`/`device`；宿主信封 data{access,refresh,user} | 全面改走 net::auth（be-02）；裸 wire 类型废除 |
| M9 | lobby 设备 | `POST /api/devices/{id}/revoke` + `/api/devices` 列表 | `DELETE /api/devices/{id}`；`/api/devices` 为 stub 空数组 | 设备管理走 `GET/DELETE /api/auth/sessions`（be-02 §3） |
| M10 | lobby WS | 握手无 token、失败 3s 固定重试 | `?token=` 必填，失败即 close | WsClient 按 be-03 §2.2 重写；指数退避 |
| M11 | auth pair | poll 返回 status:"expired" | 过期=HTTP 410 GONE（AuthServiceImpl.java:428-436） | 改判 410→重建配对（be-02 §2.3） |
| M12 | 能力发现 | docs `/api/discover` capabilities 数组 | media 的 discover 实测只有 `{service,version,api,storage}`（MediaEndpoints.java:130-140） | 改用 mDNS TXT capabilities + `/health` plugins（§5） |

vision 其余端点（批注/相册/标签/图库成员）旧客户端与服务端路由逐条核对一致（VisionEndpoints.java:64-118 vs vision api_client.rs），差异仅 docs。music 无 lyrics 端点、book 为 `/api/books/*`（非 docs `/api/book/items/*`）——实测 MusicEndpoints.java:47-60 / BookEndpoints.java:44-48，docs 条目作废。

## 4. AuthManager 与 token 存储（契约侧要点）

- 存储：`profiles/<p>/tokens.json` 明文 + 文件权限 0600（P0 必须，arch-05）；Phase 2 加 Windows DPAPI（CurrentUser scope）；**不随备份/导出**（设置页导出范围排除 tokens.json）。
- 刷新时机：**双轨**——401 即时单飞续期（默认路径）+ `expires_at` 前 5 分钟预刷新（仅作体验优化，失败不登出，以 401 兜底）。access TTL 30min / refresh 14 天轮换 / remember 30 天（AuthPluginConfig.java:36-43）。
- 多 Profile：token 按 Profile 物理隔离，不共享不导入（跨服务端密钥不通，导入必 401）。
- 详见 be-02（登录/pair/会话/LogoutRequired 广播），本节只保留契约侧口径。

## 5. 能力降级与多设备播放

- **能力发现三源**：mDNS TXT capabilities（默认 `auth,lobby,media`，DiscoveryAnnouncement.java:46）→ 服务端 `/health` plugins 清单（HealthHandler.java:42）→ 端点 404 探测（仅作辅助，单端点 404≠域不可用）。music/book 默认不在 capabilities → **隐藏入口 + 设置页明确提示「服务端未启用 XX 能力」**，不默认服务端存在（arch-01 §1.5）。
- **复合键现实**：`playback_record` 当前唯一键 = `user_id+item_id`（uk 见 V2__index.sql；表结构 V1__init.sql:81-89 无 device_id 列；PlaybackMapper.xml:15-27 upsert 按 user+item）——「media_id+device_id 复合键」与当前 schema 不符【待确认：是否为旧 standalone media 服务器的 schema】。
- **播放心跳语义**（客户端设计）：POST /api/playback/record 每 15s 节流 + 暂停/退出终报；upsert 天然幂等；续播判定 pos>90% 时长重置（media 旧客户端现况只在退出时报一次，gui.rs:721/739——心跳为新增，服务端无需改动）。

## 6. 版本兼容策略

- **建议：不加 `/api/v1` 前缀**（旧三客户端与共存期线协议均无前缀；服务端也无版本段，加前缀=破坏性变更）。版本信息经 `GET /api/meta/version`（lobby 插件版本，LobbyEndpoints.java:116-122）+ mDNS TXT version + 响应头（若服务端提供）获取。
- **客户端最低兼容**：net 启动时读 version，低于客户端 constants::MIN_SERVER_VERSION → 启动横幅提示「服务端版本过低，部分功能不可用」，不阻塞基础域（media/vision/lobby）。
- **破坏性变更灰度**：服务端并行新旧端点、旧端点保留 2 个大版本；客户端按 capabilities 位降级（§5）；灰度期间客户端同时兼容两形态的适配层放 net::client，不进域代码。
- 头部版本号（X-Api-Version）方案被否：与现有 `?token=`/Bearer 风格叠加收益低，且增加一端实现面。

## 7. 迁移共存期硬约束（不改服务端）

1. 线协议完全一致：信封/平铺双形态、字段命名、错误码一律以盘点表为准，**不向服务端提任何「为新客户端而改」的需求**（arch-04 §4.2）。
2. 单实例端口与旧客户端错开（ADR-001 修订，【待确认 #3】），新旧并行不互杀。
3. 新客户端只写 `profiles/<name>/`；首次启动 F5 导入（be-02 §2.1）。
4. 域迁移 PR 合并前，该域 bug 修复继续在旧仓库（冻结规则）。
5. WS typed event 等属优化建议，不阻塞（be-03 §5）。

## 8. 契约基线化流程与 docs 54 处置

- 基线资产：`hermitix-htpc-server/contracts/{media,lobby}-contract-baseline.txt`（冻结）+ 各插件路由源码（实测提取）+ `备份/旧项目-20261127/hermitix-lobby/contracts/openapi.json`（**旧 standalone 服务器历史参考，非统一服务端基线**）。
- 每域交付前：`inventory 表 + 路由源码 + 基线文件` 三方 diff，产出《契约 diff 归档》（新增/变更/删除 + 客户端适配说明），CI 增 R-api-server 门禁（pm-04 §4）。
- docs 54 端点处置：①可直接复用——盘点后与路由源码一致的条目（如 media 平铺组、auth 组大部分路径）；②必须重写——信封形态/字段名/路径形态描述（M1~M12 全部触达行）；③删除——music lyrics、vision captions/slideshow-config、vision 复数路径、投屏/房间状态机/60fps 游标等无服务端实现的条目（参考稿保留但标注「作废」，PM 侧落文档修订）。

## 9. 风险与待确认

1. 【待确认】playback 复合键 device 维度：若产品坚持「多设备进度互不覆盖」，需服务端加列=违反共存期铁律，须裁决（当前 LWW 行为已满足单用户多设备「最近播放优先」预期）。
2. 【待确认】lobby catalog download 外链 Range 支持（影响 be-03 续传降级路径）。
3. 【待确认】vision 域无冻结基线：S2 期间需实测提取（vision-plugin 无 contract-baseline.txt，仅 media/lobby 有）。
4. 【风险】盘点表漏标某端点响应形态 → ApiClient 双模误判（M1）——故盘点表列「响应形态」为必填且双人复核。

## 10. 盘点首批范围明细（W0 执行清单）

| 批次 | 端点组 | 条数 | 基线来源 | 工时口径 |
|---|---|---|---|---|
| B1 | auth 组（login/register/refresh/pair/sessions/logout/me/role 等） | 16 | AuthEndpoints.java:32-50 register 块逐行 | 0.5 天 |
| B2 | media 组 | 45 | media-contract-baseline.txt 已有 45 行 → 与 MediaEndpoints.java:73-113 register 块双向 diff | 0.5 天 |
| B3 | lobby 组 | 41 | lobby-contract-baseline.txt 41 行 ↔ LobbyEndpoints.java:53-104 diff | 0.5 天 |
| B4 | vision 组 | 46 | **无冻结基线**——只能从 VisionEndpoints.java:64-118 实测提取 | 1 天 |
| B5 | music/book 组 | 19 | MusicEndpoints.java:47-60 / BookEndpoints.java:44-48 | M4/M5 域交付前做（W5） |

盘点表模板示例（三列核心，实际入库为 CSV 列全 12 列）：

```
端点 | 形态 | 鉴权 | 分页语义 | 服务端证据 | 旧客户端消费点 | 差异
POST /api/auth/login | Host | 公开 | — | AuthEndpoints.java:62-78 | media auth.rs:65-97 / hermit-client lib.rs:159 | M8
GET /api/media | Raw | Bearer/?token= | page+size | MediaEndpoints.java:73,185-211 | library.rs:298-320 | 一致
POST /api/sync/push | Host | Bearer | — | LobbyEndpoints.java:111,171-184 | hermit-sync lib.rs:269 | M6
```

## 11. 对「投屏 / WS 帧协议 / 房间状态机 / 60fps 游标」盘点结论

任务规格中点名的四个差异场景，实测结论均为**参考稿臆测项，无服务端实现，条目作废**：

| 场景 | 实测结论 | 处置 |
|---|---|---|
| media 投屏指令 | media-plugin 41 条路由无投屏/cast 端点（media-contract-baseline.txt 亦无）；家庭内网投屏可由 mpv 本地播放覆盖，上屏渠道不进本期 | docs 条目删除，标注 Won't；客户端不预留 |
| vision WS 帧协议 vs HTTP 双通道 | vision-plugin 路由全为 HTTP（VisionEndpoints.java:64-118），**无任何 WS 端点**；真实双通道 = HTTP API + 预签名直链（`photo/{id}/thumb?full=`、`/original`，MediaReply/vision 直出） | WS 条目作废；「双通道」客户端适配 = ApiClient(Raw/Host) + DownloadEngine(be-03 §3) |
| lobby 房间状态机 | lobby 无房间概念；同步模型 = outbox→push/pull cursor + WS 触发器（hermit-sync/lib.rs:50-54,186-203） | 条目作废；客户端按 CQRS-lite：本地 SQLite 为读源、WS/pull 为写回流 |
| lobby 60fps 游标裁剪 | pull 为 `?cursor=&limit=`（默认 200）服务端分页裁剪（LobbyEndpoints.java:196-217），无 60fps 概念 | 条目作废；客户端拉取节流（Background 队列 5 QPS）替代频率幻想 |

## 12. 契约盘点与域交付的时序依赖

- S1.5（W0）产出 B1-B3 快照 + mockito 4 用例 → 解锁 S2 net 动工（门禁）。
- S6 各域动工前置：该域盘点批次完成（media→S6-W1、vision→W2、lobby→W3/W4、music/book→W5 前）。
- 每域 tag 前跑一次三方 diff 归档（§8），diff 非空必须逐条有「客户端适配说明」或「服务端确认无需适配」结论——**没有说明的 diff 一律判 FAIL**（防「默默改了服务端」混入共存期）。
