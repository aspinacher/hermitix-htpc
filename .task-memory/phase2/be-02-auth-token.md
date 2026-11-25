# be-02 认证模型设计（auth / TokenStore / 多设备会话）

> 作者：程不宕（后端服务工程师，fusion-refactor）
> 输入：arch-01 §1.2-3、arch-05（凭据存储裁决）、vision/auth.rs 48 行、media/auth.rs 97 行、lobby hermit-client lib.rs 60-201、服务端 auth-plugin 源码实测。
> 所有服务端字段/状态码均可按 `hermitix-htpc-server/plugins/auth/src/main/java/com/bb_docs/hermitix/auth/` 下路径复核。

---

## 1. 服务端认证契约实测（唯一事实源）

| 端点 | 方法 | 请求 | 响应 data（宿主信封内） | 备注 |
|---|---|---|---|---|
| `/api/auth/login` | POST | `{username,password,device?,remember?}`；或 `{rememberToken}` | `{access,refresh,expires_in,token_type:"Bearer",remember?,user:{userId,username,email,status,roles}}` | 限流 20 次/分（AuthPluginConfig.java:41） |
| `/api/auth/login_remember` + `/api/auth/auto_login` | POST | `{remember:"selector:validator"}` | 同上（两个路径同一 handler） | remember TTL 30 天（:43） |
| `/api/auth/refresh` | POST | `{refresh}`；或 `{remember}` | 同上（**轮换式，旧 refresh 即时失效**） | AuthServiceImpl.java:266-296「单次轮换 CAS」 |
| `/api/auth/register` | POST | `{username,password,email?}` | 201，tokenPayload | 限流 5 次/分 |
| `/api/auth/pair` | POST | 空 body | `{pair_id,qr_code_data,expires_in}` | pair TTL 60s、限流 10 次/分/IP（AuthServiceImpl.java:413-427） |
| `/api/auth/pair/{id}` | GET | — | `{status}`；bound 时加 `{access,refresh,expires_in,token_type}` | **过期 = HTTP 410 GONE，不是 status:"expired"**（:431-436+，与 media auth.rs:44 注释不符，见 be-04） |
| `/api/auth/pair/{id}/bind` | POST | 调用方自己的 Bearer | tokenPayload | 手机端确认场景 |
| `/api/auth/sessions` | GET | Bearer | `{sessions:[{id,device,createdAt,expiresAt,active}]}` | **真实设备列表来源**（:129-131,390-397） |
| `/api/auth/sessions/{id}` | DELETE | Bearer | `{ok:true}`；非本人/不存在 → 404 | 剔除单设备（:399-412） |
| `/api/auth/sessions` | DELETE | Bearer | `{ok:true}` | 剔除全部（改密/禁用时服务端也会自动全吊销，:312-350） |
| `/api/auth/logout` | POST | Bearer | `{ok:true,userId}` | 吊销当前 token |
| `/api/auth/me` | GET | Bearer | tokenPayload(user) | 资料自检 |
| `/api/devices` / `DELETE /api/devices/{id}` | lobby 兼容 | Bearer | **`[]` / `{status:"revoked",id}`（stub，不真实吊销）** | LobbyEndpoints.java:224-238 |

令牌语义（AuthServiceImpl.java:38 类注释）：access=JWT HS256（claims: userId/device/roles/accessJti/sessionId），refresh=随机 UUID（sha256 入库），access TTL 30 分钟、refresh TTL 14 天、remember 30 天；access 吊销走 revoked_tokens 表。

**三条改变旧客户端行为的硬事实**：
1. 旧 lobby 登录体发 `deviceName`，统一服务端读 `device`（AuthEndpoints.java:70）——不改则设备名永远 "unknown"。
2. 旧 lobby 刷新体发 `refreshToken`，服务端读 `refresh`（AuthEndpoints.java:93）。
3. `/api/devices` 是空壳——**设备管理必须走 `/api/auth/sessions`**，lobby 旧设备页按其渲染会永远空白。

---

## 2. 认证模型总览（net::auth）

```
AuthManager（async）
├── 账密登录    login(username, password, remember=true)
├── 扫码配对    三态机 request_pair → poll_pair → bind/get tokens（PC 侧只走 request+poll）
├── 静默续期    ensure_token_fresh()（401 单飞，be-01 §3.3）
├── 自动登录    auto_login(remember)
├── 登出        logout()：本地清理 + 服务端吊销 best-effort
└── 设备会话    list_sessions() / revoke_session(id) / revoke_all()
TokenStore（落盘）
└── profiles/<name>/tokens.json（0600；Phase 2 DPAPI）
```

### 2.1 凭据数据模型

```jsonc
// %LOCALAPPDATA%/hermitix-htpc/profiles/<profile>/tokens.json  （0600）
{
  "version": 1,
  "base_url": "http://192.168.1.10:8080",   // 与 Profile 级 last_server 一致，登录态跟地址绑定
  "device_id": "uuid-v4（首次生成后恒定）",
  "device_name": "客厅-PC（hostname + 用户可改）",
  "access": "…JWT…", "refresh": "…", "remember": "selector:validator",
  "expires_at": "RFC3339（access 到期，仅用于预刷新提示，真正以防篡改以 401 为准）",
  "updated_at": "RFC3339"
}
```

- **写入纪律**：tmp 同目录写 + `rename` 原子替换；Windows 权限位经 `PermissionsExt` 设 0600（受限环境下权限位可能被忽略 → 叠加 Phase 2 DPAPI，见 §2.6）。
- **多 Profile 隔离**：tokens.json 在 `profiles/<name>/` 内（arch-02 §2.6），token 不跨 Profile 复用；切换 Profile = 重新走认证或各自读自己的 tokens.json。
- **迁移导入（F5）**：media SQLite `cfg.last_token/remember_token`（media/cache.rs:54-75 明文 KV）、vision config.json、lobby hermit.db server 行——旧值**只导入 base_url 与设备名**；access/refresh 一律不导入（旧站 token 与新服务端密钥体系不通，导入必 401，导入后首次启动走 auto_login/重新登录）。此条【待确认：产品侧确认老用户免登录体验预期】。

### 2.2 账密登录

- 入参：username/password/remember(=true)。`remember=true` 才下发 remember（tokenPayload.java:275-277`），UI 勾选「记住我」。
- 存 TokenStore：access/refresh/remember/device_id（**登录体带 `device`，不用 deviceName**）。
- 错误：401 → 「用户名或密码错误」；429 → 「尝试过于频繁，请稍后再试」；网络错 → 复用 media auth.rs:76-83 三句文案。
- 完成后异步拉一次 `/api/auth/me` 校验 roles（家长控制/管理入口依赖，roles 进运行时缓存）。

### 2.3 扫码配对三态（PC 为主，移植 media auth.rs:10-60）

```
request_pair()                      POST /api/auth/pair      → data{pair_id,qr_code_data,expires_in=60}
   │  QR 展示：qrencode 0.14 已锁（workspace Cargo.toml:43），内容=data.qr_code_data
   ▼
poll_pair() 每 2s                   GET /api/auth/pair/{id}  → data{status}
   ├─ "pending" → 继续轮询（上限 = expires_in + 5s 余量）
   ├─ "bound"   → data{access,refresh,expires_in,token_type} → TokenStore 落盘 → 完成
   └─ 410 GONE  → 配对过期 → 自动重新 request（**不是** status:"expired" 字符串，be-04 M8）
poll 期间取消：UI 关闭对话框即中止（AbortHandle 存档）
```

- pair 限流 10 次/分/IP：自动重建最多 1 次/分钟，超限走错误提示不静默风暴。
- `bind_pair`（手机端确认）在统一客户端中是**死代码保留位**：PC 端不调；保留供未来手机端同仓实现，标注 `#[allow(dead_code)]`（对齐 media auth.rs:26 现况）。

### 2.4 静默续期与强制登出

- 401 单飞逻辑见 be-01 §3.3（vision api_client.rs:109-152 为基底）。
- **预刷新（新增）**：`expires_at` 到期前 5 分钟，Heartbeat/Auth 队列主动 refresh 一次——把旧客户端「用到 401 才续」的体验缺口补上；预刷新失败不登出（等真 401 走单飞）。
- refresh 失败 → `DomainEvent::LogoutRequired` 广播（be-01 §3.3）→ app/UiShell 统一弹「会话已过期，请重新登录」→ 清理 TokenStore access/refresh 但保留 remember（可一键自动登录）。

### 2.5 登出

- 调用 `POST /api/auth/logout`（Bearer）best-effort：失败只记日志，**本地清理必须完成**（旧 vision logout 失败静默的处理正确，api_client.rs:437-453）。
- 服务端侧：当前会话的 access jti 进 revoked_tokens；refresh 失效（AuthServiceImpl.logout:298-309）。
- 「退出登录」UI = logout()；「切换账号」= logout() + 清除 remember + 回登录页。

---

## 3. 多设备会话语义

| 能力 | 端点 | 客户端行为 |
|---|---|---|
| 设备列表 | `GET /api/auth/sessions` → `{sessions:[{id,device,createdAt,expiresAt,active}]}` | 设置页「登录设备」：当前设备（device_id==TokenStore.device_id）置顶标「本机」，其余按 createdAt 倒序 |
| 剔除单设备 | `DELETE /api/auth/sessions/{id}` | 二次确认；服务端仅允许剔自己的会话（越权 → 404，转「会话不存在或已失效」提示） |
| 剔除全部其他 | `DELETE /api/auth/sessions` | 二次确认；本会话一并失效 → 本地转为「请重新登录」流程 |
| lobby 兼容 | `GET /api/devices` / `DELETE /api/devices/{id}` | **不接 UI**（服务端为 stub 空数组/假吊销）；如 lobby 域代码直连该端点，迁移时改走 sessions（be-04 M5） |

- 设备身份：`device_id` 存 TokenStore 恒定不变；JWT claims.device 即登录时传入的 `device` 字段（AuthServiceImpl.java:124-126）——**列表里的 device 名=登录时的 device_name，改设备名需重新登录才生效**（产品提示文案）。
- 越权防护：客户端不做服务端已有的 userId 校验替代；仅前端隐藏非本人会话的剔除按钮（防御性 UI，非安全边界）。
- 家长控制联动：kid Profile 的会话被 dad 剔除 → kid 端下次请求 401 → 走 LogoutRequired 标准流程。

---

## 4. LogoutRequired → DomainEvent 广播

- 定义在 core::events（DomainEvent 封闭三变体之一，arch-02 §2.4）；net::auth 是**唯一生产者**。
- 广播点：①refresh 彻底失败（续期失败/无 refresh 且 access 401）；②用户主动 logout；③收到服务端 401 且 refresh 为空（重启后 refresh 被轮换掉的旧实例）。
- 订阅方：UiShell（弹登录/续登对话框 + 导航守卫）、各域逻辑层（中止在飞请求的 UI 回灌）、WS/下载任务（暂停或标记需重认证）。
- 约束：广播是「一次性事件」语义，UiShell 收到即消费；未订阅时的默认行为 = 不清 token、不导航，仅日志（headless 模式下由 CLI 自行退出码表达）。

---

## 5. TokenStore 落盘细节

| 项 | 决策 | 依据 |
|---|---|---|
| 路径 | `profiles/<name>/tokens.json`（arch-02 §2.6） | 多 Profile 隔离硬指标 |
| 权限 | 0600（P0 必须）+ Phase 2 DPAPI 加密 value | arch-05「tokens.json 0600 + Windows DPAPI 加密（Phase 2）」；media 明文 SQLite 为反例（arch-01 T2） |
| 原子性 | tmp + rename；崩溃不留半文件 | 单人机异常断电场景 |
| 并发 | 进程内 `tokio::sync::Mutex` 串行化所有读写；单实例锁已保证跨进程 | ADR-001 单实例 |
| 内容最小化 | 不存密码、不存 refresh 以外的敏感项；log 脱敏（只打 device_id/前缀 6 位） | hermit-core/redact.rs 有先例（lobby crates/hermit-core/src/redact.rs） |
| 兼容 | `version` 字段 + migrate（未来 DPAPI 加密封装格式） | 与 ConfigStore 版本号迁移同机制 |

DPAPI 落点：Phase 2（P2）。实现路径 `windows::Win32::Security::Cryptography::DataProtect`（CurrentUser 范围）——零第三方依赖、零权限，与 arch-05 陈述一致。

---

## 6. 与旧资产的映射

| 旧实现 | 去向 | 处置 |
|---|---|---|
| vision auth.rs 48 行（login_full/refresh_session） | auth.rs 账密 + refresh | `remember:true` 入参保留；30s 超时改为 auth 队列 15s（be-01 §3.5） |
| vision api_client.rs:109-152 单飞 | client.rs `ensure_token_fresh` | 逻辑平移，去掉临时 runtime |
| media auth.rs pair 三态 60 行 | auth.rs pair 节 | `data.pair_id`/`data.status`/`data.access` 读取路径保留（2026-11-20 修正结论）；补 410 处理 |
| lobby hermit-client lib.rs:148-200 | auth.rs | 只保留「登录成功后的设备语义」；wire 类型、`refreshToken`/`deviceName`、`/revoke` 全部废除 |
| lobby SyncEngine token 传递（lib.rs:161-181） | net::auth 提供 `token_snapshot()` | SyncEngine 改为从 TokenStore 快照取 token，不再自持 |

---

## 7. 风险与待确认

1. 【待确认】老用户「免重新登录」预期：旧三客户端 token 与新服务端密钥不通，导入策略定为「只导 base_url/设备名」——若产品侧坚持免登录，需服务端提供迁移令牌通道（= 对服务端提需求，违反 arch-04 §4.2 共存期铁律，需裁决）。
2. 【待确认】kid/mom Profile 被远程剔除后的本地体验（直接登出 vs 提示后登出）——与 COM-12 家长控制交接点对齐一次。
3. 【待确认】DPAPI 在 MSI 分发/多用户机器的行为（CurrentUser scope 下换 Windows 用户即不能解密——预期行为，写进文档）。
4. 【风险】`expires_in` 为秒级相对值，客户端落盘换算绝对时间；客户端时钟不准会导致预刷新误判——以 401 兜底为准，预刷新只作优化。