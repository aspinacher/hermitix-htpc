# 架构重构方案 · 第 1 部分：现状诊断

> 作者：梁承宇（系统架构师，fusion-refactor 团队）
> 依据：docs/方案总览/融合方案.md、docs/架构设计/{架构设计,代码结构,接口契约,业务流程}.md、docs/决策记录/ 8 文件、hermitix-htpc/Cargo.toml、hermitix-htpc-server/README.md 与 docs/03-架构方案.md、docs/任务规划/迁移任务清单.md，以及三个生产客户端的真实代码抽样。
> 所有代码结论均可按给出的文件路径复核；估算给出依据，不编造指标。

---

## 1.1 三个客户端真实代码规模（实测，非文档口径）

| 客户端 | 代码位置 | 实测 Rust 行数 | 文件数 | 巨石文件 | docs 口径 | 偏差 |
|---|---|---|---|---|---|---|
| hermitix-media | 备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/ | **4,493** | 17 | gui.rs 2,350 / library.rs 453 | ~15k 行 | 文档高估 3 倍以上 |
| hermitix-vision | 备份/旧项目-20261127/hermitix-vision/client/desktop/pc-windows/src/ | **6,397** | 9 | gui.rs 4,700 / api_client.rs 847 | ~12k 行 | 文档高估约 2 倍 |
| hermitix-lobby | 备份/旧项目-20261127/hermitix-lobby/apps/desktop/src + crates/hermit-*/ | **12,761**（desktop 6,482 + 9 crate 6,279） | 10 模块 + 9 crate | apps/desktop/src/main.rs 约占 desktop 一半；hermit-sync 1,692 | ~20k 行 | 文档高估约 1.6 倍 |
| 合计 | — | **23,651** | — | — | ~47k | **文档总量口径约为实测 2 倍** |

lobby 9 个内部 crate 实测：hermit-sync 1,692 / hermit-db 1,115 / hermit-client 910 / hermit-emulator 841 / hermit-steam 615 / hermit-core 591 / hermit-scanner 401 / hermit-platform 110 / hermit-metadata 4。

**结论**：排期、收益估算、体积基线都必须以实测为基线；融合方案 §1.1 的规模表需按本表修订（该项属需求侧文档，我只指出约束，不重写）。

## 1.2 共性能力（真实存在、有代码证据的可复用资产）

1. **主题/皮肤系统（三份同构）**
   - 备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/theme.rs（117 行）：`Theme{Dark,Light,Ocean}` + `css_for_theme()` + `apply_theme()`（gtk::CssProvider 注入）。
   - 备份/旧项目-20261127/hermitix-lobby/apps/desktop/src/theme.rs（100 行）：注释明写「色板与 media/theme.rs 完全一致（B5 拉齐口径）」——两份 Palette 常量（`#0b1220` 等）逐字节相同；lobby 版改为 adw::StyleManager 强制明暗 + CSS 叠加。
   - vision/src/theme.rs（182 行）同构。
   - 复用方式：三合一为 hermitix-ui::theme，预计 150 行，消灭 ~400 行重复。

2. **i18n（运行时表）**
   - media/src/i18n.rs（209 行）与 vision/src/i18n.rs（206 行）：均为运行时 `HashMap` + `tr()/trf()` + `Lang` 切换 + retext 注册表（media gui.rs:95「语言切换重译控件文本」）。
   - 复用方式：合并为 core::i18n；注意 docs 声称「编译期键检查」（融合方案 §3.1 i18n），两套真实实现都是运行时表——编译期键检查应改为 CI 脚本校验（键表 vs 源码 tr! 调用对账），不引入 proc-macro 复杂度（单人维护成本）。

3. **认证与凭据（三套模型，vision 最成熟）**
   - media/src/auth.rs（97 行）：扫码配对三态 request_pair/bind_pair/poll_pair + 账密 login，全部按统一信封 `data.access` 解析；注释记录 2026-11-20 无头联调修正（原读顶层恒空）。
   - vision/src/auth.rs（48 行）：`login_full`（remember=true→(access,refresh)）+ `refresh_session`（轮换式 refresh，旧 refresh 失效）。
   - vision/src/api_client.rs（847 行）：`token/refresh: Arc<RwLock<String>>` + `refresh_lock: Mutex<()>` 单飞 + 双重检查（api_client.rs:109-152 注释：「轮换式令牌下并行刷新互踩」）——这是三个客户端中唯一正确处理并发 401 续期的实现。
   - lobby/crates/hermit-client/src/lib.rs（910 行）：**reqwest blocking** + `AuthWire{user,tokenPair}` 裸 JSON（无信封）+ `map_err` 结构化错误映射 + /api/devices 管理。
   - 复用方式：net::auth 以 vision 的续期模型为基底，并入 media 的 pair 流程与 lobby 的设备管理/estruct 错误映射。**禁止**再照搬 media 的 `token: Option<String>` 裸字段（api_client.rs:31）。

4. **本地缓存（两套小实现）**
   - media/src/cache.rs（101 行）：rusqlite KV 表 cfg（last_server / last_token / 通用 pref）+ data_dir 三级回退（LOCALAPPDATA→USERPROFILE→exe 同级，注释「沙箱/精简环境下 env 可能被清空」）。
   - vision/src/config.rs（72 行）：config.json keymap + lang/theme，merge 保存。
   - 复用方式：合并为 hermitix-cache 的 KV/元数据模块；media 的 data_dir 回退链直接进 core::profile。

5. **panic 落盘（两份，vision 版更成熟）**
   - media/src/main.rs:31-51：hook 写 panic.log（无 backtrace）。
   - vision/src/main.rs:22-46：**保留默认 hook 链 + `Backtrace::force_capture()` + 时间戳**（windows_subsystem=windows 下控制台不可见，必须留痕）。
   - 复用方式：core::panic 采用 vision 版；融合方案 §3.1「install_panic_logger」落地即此。

6. **单实例锁（三种机制）**
   - media/src/main.rs:55-82：TcpListener bind 127.0.0.1:**47831**（注释「避开 vision 的 47830」），第二实例 TCP 发 "show" 唤醒。
   - vision/src/main.rs:76-106：同款 TCP 锁 **47830** + ExternalMsg::Present。
   - lobby/apps/desktop/src/main.rs:38-95：**锁文件写 PID + OpenProcess 存活探测 + FindWindowW/ShowWindow 按标题「Hermitix Lobby」唤起**（含陈旧锁自动接管）。
   - 事实：端口基座 47830 与融合方案 §6「47830 + hash(profile) % 1000」完全吻合（vision 即基座）；lobby 的 PID/标题方案是 Windows-only 内联 unsafe FFI，且标题匹配在窗口未建时失效。
   - 复用方式：统一 TCP 端口锁（47830 基座 + profile 哈希），把 lobby 的「PID 存活探测」作为端口失效后的兜底补偿。

7. **服务发现（media 与 lobby 两份，lobby 版显著更成熟）**
   - media/src/discovery.rs（88 行）：mdns crate 3.0（绑 async-std，thread + block_on 驱动），服务类型 `_hermitix._tcp.local.`，注释：「旧 lobby/media 两类型已合并为统一 _hermitix._tcp.local.，此前沿用旧类型导致永远发现不了」。
   - lobby/crates/hermit-client/src/discovery.rs（291 行）：**mdns_sd 同步 API** + `_hermitix-lobby._tcp.local.` + TCP /healthz 子网扫描兜底（254 主机 × 端口 8082/8080 + 400ms 超时 + 线程分片）+ 30s 结果缓存/5s 空结果冷却（防风暴）+ **6 个单测**（含「非本服务不误报」「冷却期零流量」）。
   - 复用方式：net::discovery 以 lobby 实现为基底移植，服务类型换成与服务端一致的值（见待确认 #1）。

8. **异步线程模型（media/vision 已验证，lobby 例外）**
   - media/src/gui.rs 头注释：「网络（reqwest/tokio）全部在工作线程执行，界面更新只经 async-channel 回主线程，工作线程不触碰任何 GTK 控件」；`UiMsg` 枚举（gui.rs:43-68）是域内唯一回主线程消息。
   - vision 同款（gui.rs 头注释「对齐 hermitix-media 实测模式」+ AtomicU64 世代取消）。
   - **lobby 完全不同**：std::sync::mpsc + db_actor（apps/desktop/src/db_actor.rs:59、games_page.rs:79、main.rs:105/2958/3054、hermit-sync/lib.rs:89），全仓库 0 处 async_channel。
   - 含义：ADR-005「沿用 hermitix-media 已验证的 async-channel 线程模型」对 media/vision 成立，对 lobby 是**改造项而非沿用项**——lobby 迁移预算必须包含 UI 消息机制重接。

## 1.3 技术债清单（均有代码事实）

- **T1 UI 巨石与逻辑混杂**：vision gui.rs 4,700 行 / media gui.rs 2,350 行 / lobby main.rs 约 3,000 行，业务判断与 GTK 深度纠缠（如 vision gui.rs 内联 Viewer 状态机）。与目标态「逻辑层无 gtk、表现层只收 UiMsg 渲染」（代码结构.md §6 铁律）差距最大，是迁移**最大成本项**。
- **T2 配置与凭据三套且不安全**：SQLite KV（media）/ config.json（vision）/ %APPDATA%theme.txt + hermit.db（lobby）；media 把 access token **明文存 SQLite cfg 表**（cache.rs:54-75 remember_token/last_token）。统一 Profile 需一次性迁移 + 权限收紧（0600）。
- **T3 网络栈分裂**：reqwest 0.11 async（media/vision Cargo.toml:16/18）vs reqwest 0.12 **blocking**（lobby apps/desktop/Cargo.toml:23）；凭据模型三条（见 1.2-3）。统一 workspace dep 锁 reqwest 0.12 意味着 media/vision 需 0.11→0.12 升级（语义兼容、CI 验证即可）。
- **T4 数据库栈分裂**：rusqlite 0.29 bundled（media Cargo.toml:25）vs **sqlx 0.8 sqlite**（lobby workspace Cargo.toml:20 + crates/hermit-db 1,115 行 + 迁移）。hermitix-htpc/Cargo.toml 已锁 rusqlite/r2d2 主线 → lobby DB 层需重写（SQL 文本约 90% 可平移，sqlx 宏改 rusqlite params）。
- **T5 GTK 版本命名与组件范式分裂**：media/vision `gtk4 = "0.11"`（纯 GTK4 + 自绘 CSS，**无 libadwaita**）/ lobby `gtk = { version = "0.9", package = "gtk4" }` + `libadwaita = "0.7"`（apps/desktop/Cargo.toml:8-9，adw 组件 + StyleManager）。统一进程内两种范式并存，皮肤/组件需三源合并，**不能**以 libadwaita 全量重写已打磨界面。
- **T6 服务类型字符串三处不一致**（发现即失效级）：media `_hermitix._tcp.local.` / lobby `_hermitix-lobby._tcp.local.` / 融合方案 §3.2 与接口契约 `_hermitix-htpc._tcp.local.`。必须与 hermitix-htpc-server Discovery 插件的实际发布值对齐（【待确认 #1】）。
- **T7 文档与实现脱节**：决策记录 8 文件仅 4 份独立内容（见 arch-03）；docs README 声称「adr-001~008 独立文件」与实际不符；规模表高估 2 倍（见 1.1）。
- **T8 小瑕疵（无害但入档）**：media/src/main.rs:52-53 重复 `#[cfg(feature="gui")]`；media/src/theme.rs:100-117 apply_theme 对同一 provider 先 add 再 remove 再 add（结果正确、语义混乱）。
- **T9 生产在役代码仍在高频迭代**：git log 近 10 条中 7 条是 vision 的修复/文档（round 242~247），「247 轮修复」的工作流未停——迁移期存在「改旧仓库还是改新仓库」的双写风险（迁移策略给出冻结规则）。

## 1.4 可复用比例结论（对融合方案 §1.2「~40% 复用」的修正依据）

- 可直接近乎原样提升到 core/net/cache/ui 的代码：theme ~400 + i18n ~420 + auth/token ~450 + cache/config ~170 + panic/锁 ~350 + lobby discovery ~291 ≈ **2,080~2,300 行**。
- 加上拆分可救回的表现层公共件（卡片/网格/Toast/对话框，来自 media ui/library_page.rs、lobby games_page 等），共用层目标 ~6.5k 行（架构设计.md §1.1 估算）中约 **60~70% 有真实来源**，其余按方案新写。
- **因此：**
  - 「~40%」作为 **core/net/cache/ui/settings 五个共用 crate 内部的资产复用率** 可信；
  - 作为 **客户端整体复用率** 会误导排期——按实测口径，整体有效复用 ≈ **20~25%**（4.7~5.9k / 23.6k），其余是逻辑层重排与 UI 拆分改造。
- 单人 + AI agents 的生产方式下，这 20~25% 大多是可机械搬运的「低风险行」，真正风险在 gui.rs 拆分（不可机械搬运）。

## 1.5 与需求侧（PM）的架构约束接口（只指出，不重写需求）

- 107 功能点中 music/book 域对应服务端插件「规划中」（融合方案 §1.1）→ 客户端必须按 /api/discover capabilities 位降级（契约 §2.1 已有 capabilities 数组），缺能力位时隐藏入口 + 明确提示，**不能**默认服务端存在。
- PQ0~P5 质量门禁与「3 周 P0」排期存在容量冲突（单人 + AI 的现实产能，见 arch-04/06）→ 建议 PM 侧把 P0 范围收敛为 media+vision+lobby 三域对等迁移，music/book 降为 beta 开关骨架（ADR-007 已留此退路）。
