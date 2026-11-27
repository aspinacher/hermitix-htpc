# ops-03 Feature Flag / 灰度回滚 / 监控日志（devops-engineer / Phase 3）

> 输入依据：arch-02 §2.1/§2.4/§2.5/§2.6、arch-04 §4.5（里程碑 tag + 双闸）、arch-06（七条硬指标 SLO）、pm-02 §1（standard 渠道裁决）、docs/决策记录/ADR-007、docs/发布流程/发布流程.md §5/§6/§9、hermitix-htpc/config.example.toml、phase2 be-01（traceId 进日志）、arch-02 对 media/src/library.rs 日志模式与 vision/src/main.rs panic hook 的引用。

## 0. 现状取证

| 资产 | 现状（可复用模式） | 证据路径 |
|---|---|---|
| 日志轮转 | `LOG_ROTATE_BYTES = 5MB`，超限 rename 为 app.log.old 保留一代，落 %LOCALAPPDATA%\<app>\ | 备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/library.rs:5-20 |
| panic 落盘 | `install_panic_logger()` 写 panic.log + backtrace | 备份/旧项目-20261127/hermitix-vision/client/desktop/pc-windows/src/main.rs:21-46 |
| 运行期域启停雏形 | `[experiments] music_enabled/book_enabled` 默认 false | hermitix-htpc/config.example.toml（version=4） |
| 渠道词表冲突 | `[updater] channel="stable"`，词表 stable/beta/minimal/nightly——**无 standard，且把编译期 headless 与运行期 channel 混列** | 同上 + pm-02 §1 |

## 1. Feature Flag 渠道分层落地（编译期与运行期双机制的责任切分）

arch-02 §2.2-10 已修正「features 与 channel 双机制重叠」；ops 落地口径：

| 机制 | 载体 | 职责 | 不可越界 |
|---|---|---|---|
| **编译期** | cargo features（app feature hub，ops-01 §4.4） | 裁剪二进制：域 crate 是否进包；决定安装体积与 CI 测试矩阵 | 运行期改不了；用户改配置不能让二进制长出域 |
| **运行期** | config.toml 的 `[experiments]`/`allowed_domains`（每 Profile 独立） | 同二进制内域的启停与可见性（ADR-007：music/book beta 默认隐藏）；热加载（core::config watch<u32>） | 不能让编译时裁掉的域出现 |

### 1.1 features × 渠道 × 域 映射表

| 渠道 | app features | 含域 crate | 运行期 experiments 默认 | 版本后缀 |
|---|---|---|---|---|
| headless | 无域（core/net/cache+CLI） | — | — | `-headless.<git>`（不打 tag） |
| minimal | media, vision | media, vision | 无开关项 | `1.2.3-minimal` |
| standard | media, vision, lobby | +lobby | music/book 不编译 | `1.2.3`（stable 基线） |
| full | standard + music + book | +music, book | music_enabled=false / book_enabled=false | `1.2.4-beta.N` |
| nightly | full + 实验特性 | 同上 | experiments 默认 true | `1.2.4-nightly.YYYYMMDD` |

（渠道词表与版本号正则以 docs/发布流程/发布流程.md §1.1 为准；standard 为新稳定渠道，full 即原 beta。）

### 1.2 单一事实源裁决：build.rs 注入渠道，配置只选更新源

- **渠道的唯一事实源 = 编译期常量**：`xtask build --channel <c>` 设 `HERMIT_CHANNEL=<c>`，`app/build.rs` 生成 `core::constants::CHANNEL`（`env!("HERMIT_CHANNEL")`，未注入时编译失败——宁可构建炸不可静默默认 stable）。
- **运行期 `updater.channel` 只是「订阅哪个更新源」**：合法值收敛为 `{standard, full, minimal, nightly}`；headless 是编译期概念，**禁止作为运行期值**。
- 选型理由（vs channel.toml / 纯环境变量）：channel.toml 与环境变量都是运行期可变物，会让「stable 二进制订阅 nightly feed」这种错配发生——version feed 错配等于让普通用户装到实验版；build.rs 注入使「二进制自带渠道」不可伪造，配置层的职责干净地收缩为选 feed。
- **词汇表迁移（存量 config version=4 → 5，ConfigStore 版本迁移内完成）**：`stable→standard`、`beta→full`、`minimal→minimal`、`nightly→nightly`；越界值（如残留 `headless`）→ 回退 `standard` + app.log `warn`。示例文件同步改注释（hermitix-htpc/config.example.toml 的 [updater] 段由 ops 提 PR）。

## 2. 灰度发布（家庭内网场景：没有公网流量百分比，只有装机与 Profile）

现实约束：单一 HTPC 主机 + 至多 2~3 台装机（主机/备用/开发机）、dad/kid/mom 三 Profile——「5%/20%/100%」落地为**按装机 × 按 Profile 分批**，灰度手段 = experiments 开关 + 渠道降级 + kiosk 白名单。

| 档位 | 对象 | 手段 | 观察窗口 | 观察指标（达标才晋升） | 晋升/熔断条件 |
|---|---|---|---|---|---|
| T0 5% | 开发机全 Profile（或主机 canary Profile：dad，最活跃→问题最快暴露） | 装新 MSI + experiments 新域仅 canary Profile 开 | 48h | 冷启动 P95<3s；域切换 P99<500ms；panic=0；mpv 4K 播放 10 片 0 崩；内存<800MB；app.log ERROR≤2/天 | 全达标→T1；任一熔断→回滚（§3） |
| T1 20% | 备用机全 Profile + 主机 kid/mom（低时长档，dad 保留观察） | experiments 按 Profile 灰度开；kiosk Profile（COM-13）钉上一版本 | 48h | 同 T0 + kid 管控过滤回归 0（COM-12） | 同左 |
| T2 100% | 全部装机全部 Profile | dad Profile 开新域；AppInstaller 放量 | 7 天 | 同 T0 + 崩溃率<0.1%/日（发布流程 §9.1）；用户反馈包 0 份新增 | 观察期满→关闭灰度标记，转入常规发布 |

**熔断（一票否决、立即执行）**：panic ≥1 次（播放/切域路径）；启动失败率 >5%；冷启动 P95 >3s 连续 3 次；域切换 P99 >800ms（发布流程 §9.1）；安全类（token 明文落盘回归）无限额。

## 3. 回滚机制（三层 + 决策树，无回滚不上线）

| 层 | 手段 | 耗时 | 适用症状 | 验证方式 |
|---|---|---|---|---|
| **L1 配置回退** | `[experiments]` 关开关 / `updater.channel` 降级 / kiosk Profile 切回 last-good；config watch 热加载，**不重启** | <1 min | 新域可见性错误、实验功能异常、误开 beta 域 | app 日志出现 `config reload v+1`，域 Tab 恢复预期；三 Profile 交叉无串扰（arch-06 §多 Profile） |
| **L2 版本回退** | 装回上一里程碑 tag MSI（arch-04 tag：`v0.1.0-w0-skeleton`~`v0.1.0-w5-release` / 稳定 `vX.Y.Z`）；AppInstaller 回指上一版；数据目录不动（ops-02 §6.3 结构性保证） | ≤10 min（本地 MSI 现成） | 二进制缺陷、崩溃、性能回归、灰度熔断 | 版本号/traceId 命中旧构建；冷启动/切域指标恢复；panic.log 无新增 |
| **L3 数据回退** | 停用迁移产物 + 恢复 `meta.db` 迁移前整库 copy（数据线双闸；对齐 db-03：先备份后迁移、失败即恢复；db-03 未交付前以「预迁移整库 copy」为最小闸） | ≤30 min | 首次启动迁移 F5 写坏配置/库、schema 迁移失败、缓存损坏 | 旧库 copy 还原后 ConfigStore 版本号与库 schema 版本一致；app.log 记 `rollback data` |

**回滚决策树（按症状走，禁止跳层）**：

```
异常出现
├─ 配置/可见性类（Tab 多一块、开关状态错、feed 错）→ L1（1 min，免重启）
├─ 同一个二进制问题（崩溃、卡死、指标越界、mpv 不播）→ 先 L1 隔离到单 Profile 判断
│   ├─ 仅新域相关 → L1 关域保版本
│   └─ 全域/启动路径 → L2 版本回退（tag MSI）
└─ 迁移/数据库类（启动即迁移失败、库打不开、数据丢失迹象）→ 先 L2 止雪（回到迁移前版本）
    └─ 确认迁移缺陷后 → L3 恢复整库 copy + 修 F5 再试
```

**回滚演练**：每发版执行一次「L2 10 分钟回退」演练（装新版→观测 5 min→回退旧 tag MSI→验证），演练记录进发布检查单（ops-02 §8 验收项、发布流程 §6.3 回滚验证清单）。

## 4. 监控与日志（单人 + AI agents：全部本地化，无外部服务依赖）

### 4.1 日志体系（tracing 落地）

- **统一入口 `hermitix-core::log`**（M1 交付）：app main 一次 init：`tracing_subscriber::fmt()` + `EnvFilter`（默认 `info`，`RUST_LOG` 覆盖）+ 自定义 `RollingWriter`（**照搬 media 模式：5MB 滚动为 app.log.old 保留一代**，library.rs:5-20）。
- **落盘位置裁决**：`%LOCALAPPDATA%\hermitix-htpc\profiles\<name>\app.log`。**修正 vision 现状**——`log_app` 写 exe 同级目录（main.rs:49-61）在升级覆盖/卸载时丢失且多 Profile 混写；arch-02 §2.6 的 Profile 树为唯一写入点。
- **panic.log**：vision `install_panic_logger`（main.rs:21-46）迁入 `core::panic`，写 `profiles\<name>\panic.log`，含 backtrace；同一格式固定 `[utc] panic: ...\nbacktrace:/n...`。
- **traceId 贯通**：net 层所有失败 `tracing::warn` 必带字段 `trace_id / method / path / status / elapsed_ms / queue`（be-01:186 义务）；宿主信封 `{code,message,data,traceId}` 的 traceId **只进日志与用户可见错误提示**，不上抛、不进 UI 崩溃（be-01:132）。

### 4.2 三类性能埋点（对齐 arch-06 SLO）

| 埋点 | 采集点 | 形态 | SLO（arch-06） |
|---|---|---|---|
| 冷启动 | main 入口时间戳 → 首帧可交互时间戳 | span `perf.cold_start`，字段 ms/profile/channel | <3s（P95） |
| 域切换 | DomainRegistry switching 防抖起止（arch-02 §2.5） | span `perf.domain_switch`，字段 from/to/ms | <500ms（P99），压力 100 次 0 死锁 |
| 首屏域 init | DomainInstance::init 同步壳完成点 | span `perf.domain_init`，字段 domain/ms | <300ms |

- 均落 app.log；`cargo xtask bench`（CI 每日 bench job）汇总 P50/P95 进基准报告（arch-06 §冷启动「CI benchmark job 汇总」）。

### 4.3 告警分级与通知（无专职值班→本地阈值 + 主动巡检）

| 级 | 触发 | 通知渠道 | 响应 SLA |
|---|---|---|---|
| P0 | panic.log 新增（播放/切域路径）；启动失败率>5%；迁移写坏数据 | 本地弹通知 + 反馈包自动导出 | 立即熔断 §3；24h 内修复或回退 |
| P1 | 冷启动 P95>3s 连续 3 次；域切换 P99>800ms；app.log ERROR>10/天 | 周一自检清单汇总 | 72h |
| P2 | 体积超门禁、覆盖率下滑、日志 >2 配额 | CI/自检报告 | 下一迭代 |

单人现实：P0/P1 靠**用户（家庭成员）+ 本人**两条腿；发布后 72h 为主动盯梢期（每天一次 grep 巡检，§5）。

### 4.4 一键导出反馈包（隐私优先，零服务端）

设置→关于→导出反馈包 → Desktop 生成 `hermitix-feedback-YYYYMMDD-HHmm.zip`，内容：`app.log` + `app.log.old`、`panic.log`、`config.toml`（脱敏）、系统信息（OS/arch/版本/渠道/mpv 版本/GTK 版本）、最近 50 条 ERROR 日志。**脱敏红线**：tokens.json 永不打包；config 脱敏 `pin_hash`/代理密码；`server_url` 默认保留（家庭内网 IP，用户可勾选剔除）。上传靠用户经 IM 手动发送，不建上报服务（隐私与单人运维成本双赢，Sentry 类方案暂缓——待确认 #2）。

## 5. 单人 + AI agents 的自检清单（命令级，可挂 automation）

**每周（周一 09:00，建议挂 scheduled automation）**：

```bash
cd D:/workspace/hermitix-htpc/hermitix-htpc
cargo xtask doctor                      # toolchain/GTK/mpv/PATH 体检
cargo xtask conflicts                   # R1~R6+B1~B3 依赖图断言
cargo xtask check-headless              # 无 GTK 核心层编译门禁
cargo xtask test --features full        # 全量测试
cargo xtask size-gate --channel standard # 体积门禁（有产物才跑）
# 日志巡检（替换 <P> 为 profiles 目录）
grep -c "ERROR" "%LOCALAPPDATA%"\hermitix-htpc\profiles\<P>\app.log   # P1 阈值 >10/天
ls -l  "%LOCALAPPDATA%"\hermitix-htpc\profiles\<P>\panic.log          # P0：存在即复盘
du -sh "%LOCALAPPDATA%"\hermitix-htpc\profiles\<P>\cache              # vs config max_size_mb=2048（config.example.toml [cache]）
```

**每发版（对齐发布流程 §7，ops-02 §8 验收）**：体积门禁绿 → MSI 安装/升级/卸载全流程 → 灰度 T0 晋升记录 → L2 回退演练一次 → panic/ERROR 72h 盯梢期满 → 复盘一行入 CHANGELOG.md。

## 5.5 版本指纹与灰度留痕（可复核性）

- 每构建注入 `version+channel+git_sha` 三元组（build.rs，§1.2），写进 app.log 首行与反馈包 system info——用户报「卡」时，运维 30 秒对齐到具体 tag/commit，不用猜。
- 灰度每次放量在 `.task-memory/phaseN/rollout-log.md` 追加一行：`日期 | 档位 | 对象(装机/Profile) | 指标实测 | 结论`——单人团队的「发布台账」，替代评审会。
- `cargo xtask conflicts` 的 R7（passthrough feature 漏声明断言，ops-01 §4.4）与渠道表冲突时 CI 红——渠道语义有代码断言兜底，不靠文档自觉。

## 6. 待确认

1. **updater 新词表（standard/full）需产品主人签认**：config.example.toml version=4 → 5 迁移是破坏性词表变更，存量 3 台装机需 F5 迁移覆盖；pm-02 已建议新增 standard，签认后 ops 提 PR 改示例文件与 §1.1 表。
2. **db-03 未交付**：数据线双闸细节（备份位置/校验和/失败判据）以 db-03 为准，本方案 §3 L3 暂以「预迁移 meta.db 整库 copy」为最小闸，待 db-03 落地后对齐。
3. **崩溃是否上报服务端**：hermitix-htpc-server 有无心跳/崩溃聚合 backlog（发布流程 §9.1 的 Sentry/客户端心跳）；单人场景默认不上报，待服务端排期。
4. **告警通知渠道**：家庭场景无 IM webhook 依赖前，P0 只走本地弹窗+反馈包；是否对接（企业微信/QQ 邮件）由主理人定。
