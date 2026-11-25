# 架构重构方案 · 第 6 部分：非功能性指标与验证方法

> 对接融合方案 §1.3 七条硬性指标 + §11 质量内建；每条给出「目标 / 实现手段 / 验证方式 / 当前基线与风险」。不编造未实测数字——凡未测的标【待确认】或给测法。

| 指标（§1.3） | 目标 | 实现手段 | 验证方式 | 基线/风险 |
|---|---|---|---|---|
| 二进制体积 | strip+LTO **full <70MB / minimal <45MB** | profile.release strip+thin LTO+O2+cgu=1；超限切 release-lto（fat LTO+O3 已备）；依赖净删除 async-std/mdns/sqlx；minimal 走 features 裁剪；rusqlite bundled 只链一份 SQLite | CI 基准 job：`cargo build --release` 后 `ls -lh` 全矩阵（minimal/stable/beta/nightly/headless）记入产物元数据 | **唯一实测锚点**：lobby/apps/desktop/Cargo.toml:29 注释「debug exe 225MB → strip+thin LTO 预计 <30MB」。五域全量 + GTK + windows WIC crate 增量未测【待确认 #4】；超标 → minimal 渠道 + dep trim（§9 兜底） |
| 冷启动 | 首屏可交互 **<3s** | Phase0 只做：Profile/锁/panic hook + ConfigStore/meta.db/NetStack 三者 tokio::join 并行；GTK Application+UiShell；首域 init 只注册壳 | 自动化计时：main 入口/首帧可交互两点时间戳写入 app.log（vision/src/main.rs:49 的 log_app 已有模式，统一后走 tracing），CI benchmark job 汇总 | GTK4 进程 init ~数百 ms 量级（未实测精确值）【待确认 #5】；域库懒 ATTACH 后启动 I/O 从 5 库降为 1 库 |
| 首屏域初始化 | **<300ms** | DomainInstance::init 拆「同步壳<50ms」与「异步数据装载」；数据首帧从本地缓存渲染，网络经 UiMsg 回灌 | instrument init 耗时 tracing span，CI 基准报告每域 P50/P95 | media 冷缓存下列表依赖网络（无本地 items 表）——首屏从空态+spinner 起，<300ms 指壳而非数据；数据策略【待确认 #6】 |
| 域切换 | 4K硬解↔相册 **<500ms，零回归，压力 100 次** | 旧域 shutdown=abort_all+Drop RAII（毫秒级）；新域 init 同步壳；NavStack push 本地快照；switching AtomicBool 500ms 防抖 | 集成测试（xtask/bench）+ 真实 4K→相册→4K 手动脚本；Guard 并发抢占单测（§8 W1 已有项） | Guard 仲裁时序见 arch-02 §2.3；try_acquire 非阻塞 + 500ms 宽限 + 降级路径（禁 panic） |
| 进程模型 | **单进程、单主线程、单 GTK Application** | 单 exe；域间不派生进程；所有非 GTK 工作 tokio::spawn/spawn_blocking | 进程树检查（CI 冒烟期 dump 进程树） | **口径修正**：media 经 src/player.rs 外挂 mpv 播放是既定架构——「单进程」指自家进程唯一，mpv 播放子进程在验收口径中豁免声明（需写入验收模板） |
| 域隔离 | 域 crate 互不依赖 | R1~R6 规则（代码结构.md §1.3） | **xtask conflicts**：基于 `cargo metadata` 依赖图断言（①域间 0 边 ②域只准依赖 core/net/cache/ui/settings ③共用层只准依赖 core ④core 无 path 依赖 ⑤app 行数门禁 ⑥grep 门禁：net/cache/core 出现 `use gtk` 即失败）+ PR 模板 | **重要修正**：cargo-deny 的 bans 主要覆盖外部依赖，对 workspace 内部 path 依赖的覆盖不可依赖（社区已知限制）——域间零依赖检查**不能**只靠 cargo deny；cargo deny 保留用于外部 license/security/sources |
| 多 Profile | 配置/缓存/DB/Token **完全分离** | ProfileResolver 统一拼接；dad/kid/mom 三实例并行 | 并行启动三实例：各自改设置/缓存/token，交叉断言互不影响；目录树快照比对 | 端口 47830+hash(profile)%1000【待确认 #3】；tokens.json 0600（P0）/DPAPI（P2） |
| 可靠性（§11） | 域切换 100 次 0 死锁；4K 播放 10 片 0 崩溃 | Guard RAII + abort_all + panic hook | 发布阻断门禁 | 沿用 docs 门槛 |
| 性能（§11 补） | 内存 <800MB（4K） | gui.rs 拆分后作用域释放（vision Viewer.raw_bytes 等大字段随域 shutdown 释放） | 压力测试期任务管理器采样 + CI 采样上报 | 基线未测【待确认 #7】 |
| 测试分层（§11 修正） | core/net/cache/ui ≥70% 单测；域逻辑层 ≥60%；集成测试 100%；UI 以 headless 编译+导航冒烟 | lobby discovery 6 个单测直接搬入；域逻辑层（types/api/viewer/slideshow）纯函数化后可测 | CI 矩阵 media/vision/music/book/lobby/full/headless × check/test/clippy | docs 原「单测覆盖率>80%」一刀切对 UI 巨石迁移不现实——分层设槛，保集成 100% 不降 |

## 质量门禁对齐（PQ0~P5 对接点）

- PQ0（开工）：S0 骨架 + xtask conflicts 空图通过 → 我方可签字。
- PQ1（共用层固化）：net/cache/ui 单测 ≥70% + 域零依赖图断言 + mockito 契约测试。
- PQ2（单域对等）：每域 tag + 对等冒烟清单（4.5 闸 2）。
- PQ3（全域集成）：full features 全量 CI 绿 + 域切换压力 100 次。
- PQ4（发布就绪）：体积/启动/切换三项 CI 基准达标 + MSI 全流程（安装/更新/卸载保留数据）绿。
- PQ5（监控）：panic.log + app.log + 崩溃上报脱敏链路验证。
