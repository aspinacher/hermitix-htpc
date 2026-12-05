# ws 队列长度埋点（P1-7）交接

> 批次：P1-7（07-内存治理方案 §3.3「判别方法」销项；P1-1 交接挂起项，P1-6 收官后到期）｜日期：2026-12-03｜状态：收官

## 1. 任务目标

销项 07-内存治理方案 §3.3「判别方法」第二项「ws 通道队列长度埋点」——P1-1 已把命令通道改为有界 drop-oldest（`take_dropped` 事件即观测源），但 depth/累计丢帧的埋点接线缺失（P1-1 交接明言「随 UI 哨兵批（P1-6 上下文）再做」；P1-6 已收官，本项到期兑现）。

## 2. 完成范围

**net 半边（`crates/hermitix-net/src/ws.rs`）**——

- `CMD_CHANNEL_CAP` 私有 → **公开**（护栏常量口径同 P1-1：非业务配置、不走 `WsConfig`；公开供上层算填充率 `len/cap`）；
- `CmdQueue` **双丢帧计数**：`dropped`（增量，`take_dropped` swap 归零供 `WsEvent::CommandDropped` 事件——P1-1 语义不变）+ `dropped_total`（**累计，只增不回零**，供埋点单调基线）；
- `len()` 去 `#[cfg(test)]` 门控（原仅测试可见 → 句柄观测面数据源）；
- 新增 `WsHandle::cmd_queue_len()` / `dropped_total()` 两个公开观测出口（活句柄可读，无副作用）；
- 模块 doc 补 P1-7 段（双计数解耦理由：事件要增量、埋点要单调基线）；
- 单测 1 新（`cmd_queue_gauge_len_and_cumulative_dropped`：空队零值/深度封顶/未越顶不计/越顶即增/**增量归零不影响累计**/消费一帧后续越顶累计跨窗口累加 1+3）；集成测试（test_ws_sync）活句柄 gauge 断言 2 条（空闲零深度、零累计）。

**lobby 半边（`crates/hermitix-lobby/src/sync/mod.rs`）**——

- 护栏常量 `WS_GAUGE_EVERY_CYCLES = 10`（主循环 3s/轮 × 10 轮 ≈ 30s，对齐 07 §4.1 应用层指标采集频率 30s——相关性采样须同节律；常量附理由注释）；
- 可测接缝 `ws_queue_gauge_line(cycle, len, cap, dropped_total, &mut last_dropped) -> Option<String>`（替代内联采样，与 P1-1 `ws_event_action` 同范式）：三判据——**周期**（每 10 轮一次）/ **水位**（`len*2 >= cap` 深度过半即时报，不被周期稀释）/ **丢帧**（累计较上次采样上升即时报并带增量）；静默路径（非周期 + 空队 + 无增量 → `None`，零日志刷屏）+ `cap=0` 退化防护 + 采样基线随每次采样推进；
- 引擎主循环每轮采样（句柄存活才有队列；token 缺席/Failed 重建间隙无句柄即静默），出行格式 `[sync] ws cmd queue gauge: len=../.. dropped=+../.. total=.. (periodic)`；
- 单测 1 新（`ws_queue_gauge_line_periodic_backlog_and_drops`：八场景——静默/周期行三断言/半满即时/不过半边界/丢帧即时带增量/同累计不重复/cap=0 退化）。

**文档**：07 §3.3 新 bullet + 判别方法销项 + P1 表 P1-7 行 + F5 行；P1-1 / P1-6 交接剩项销项；本交接。

## 3. 关键改动与决策

- **累计与增量双计数解耦**：`take_dropped` 的 swap 在读循环顶部每次归零（P1-1 事件语义），埋点若复用同一计数器，其基线会被事件消费反复抹平 → 累计必须独立原子、只增不回零。红链探针 N1（`dropped_total` 改读会被 swap 归零的增量计数）实证「累计不回零」断言转红。
- **接缝而非内联**：三判据从主循环提取为纯函数——八场景可单测、机制可红链证伪；主循环只余「采样 + 出行」两行。野生分支静默吞判据的风险由断言把关（P1-1 同教训）。
- **不接 UI/ui log panel（本轮范围裁决）**：P1-1 交接原始意图为「接 UI 哨兵批」，但现状是 `SyncEngine::spawn` **仅 tests/dual_device.rs 调用**（生产 app 零 WS 会话消费点；media 引擎 WS 触发 TODO 未接线；UiMsg 通道未终裁）——无消费面的埋点即死代码，强接 UI 等于为幻觉功能铺路。诊断面取引擎既有 eprintln 范式（07 §7 口径：测试/soak 环境进程内可采、`[sync] ws cmd queue gauge` 可 grep），UI 接入挂 sync 引擎生产接线后原样继承三判据。
- **护栏常量口径**：节律 10 轮、水位过半为运维判据非业务阈值，按 P1-1 `CMD_CHANNEL_CAP` 先例保持引擎内私有常量并注释理由；与 P1-6 `[leak_sentinel]` 走 ConfigStore 的区别=后者有生产消费面。
- **红链证伪（四处，均先红后复原复绿；只改机制、不改被测试引用的常量，备份 `/tmp/p17_*.bak`，复原后与备份 diff 为空）**：
  - N1（net）：停独立累计计数 → 「累计不回零」断言红；
  - L1（lobby）：停周期判据 → 周期行 expect 红；
  - L2（lobby）：停水位判据 → 半满行 expect 红；
  - L3（lobby）：停丢帧判据 → 丢帧行 expect 红。

## 4. 验证方式及结果

- `cargo test -p hermitix-net`：lib **74**（73+1 新）+ s15 gate 2 + resume 12 + envelope 16 + ws 集成 5，全绿；
- `cargo test -p hermitix-lobby`：lib **119**（118+1 新）+ 7 个测试二进制，全绿；
- `cargo fmt --all -- --check` 净；`cargo clippy --workspace --all-targets` **0 告警**（修一处 `manual_is_multiple_of`：`cycle.is_multiple_of(WS_GAUGE_EVERY_CYCLES)`，与存量 `collect_outbox` 同款调用式）；
- workspace 全量 `cargo test --workspace`：**975 passed / 0 failed**（973+2 新，全量重定向判真退出码 CARGO_EXIT=0）；
- xtask conflicts **11/11 PASS**；check_docs **PASS（96+1 篇/107 卡/0 违规）**；audit_trace **PASS（107/0）**；
- 红链四探针见 §3；冒烟属 CI 链未单跑（本轮零 app 装配面变更：run_gui 未接线，无冒烟回归需求）。

## 5. 已知限制或风险

- **生产装机零观测输出**：app 未启动 sync 引擎（game/lobby 域离线同步未接线，属独立功能点非本轮范围），gauge 在 GUI 装机不产数；观测面 = dual_device 集成/soak 环境，引擎生产接线后三判针自动继承生效。
- **周期为近似 30s**：以引擎轮次计（recv_timeout 3s + 轮内 push/pull HTTP 耗时），token 缺席轮不占总线但 cycle 仍计，实际周期间隔 ≥30s 量级。
- **日志面为 eprintln**：与引擎既有 `[sync]` 日志同范式（stderr；GUI 装机 stderr 未必可见）——生产接线时应同时落 UI/日志文件（随 UiMsg 通道终裁）。
- 水位判据 `len*2>=cap` 以过半为即时阈值：低于半满的缓增积压只走 30s 周期行（诊断够用，非告警通道）。

## 6. 未完成事项

- sync 引擎生产接线（WS 触发会话启动路径：登录会话持引擎、token 变更 set/clear、Profile 切换收尾）+ UiMsg 通道终裁——届时埋点可直输 UI 指示器/日志面板。
- 真机僵死 TCP 过载回归（P1-1 §5 同条：过载 → 丢帧计数 → 补拉数据一致）。

## 7. 后续接手所需上下文

- net 侧：`crates/hermitix-net/src/ws.rs` `CmdQueue` 结构体 doc（双计数解耦）+ `WsHandle::cmd_queue_len`/`dropped_total`；模块 doc P1-7 段。
- lobby 侧：`crates/hermitix-lobby/src/sync/mod.rs` `ws_queue_gauge_line` 接缝（判据口径在 doc 注释）+ 主循环采样块（句柄存活才采）。
- 前史：P1-1 [ws命令通道有界化.md](ws命令通道有界化.md)（有界化与 CommandDropped 事件）；P1-6 [泄漏哨兵原型.md](泄漏哨兵原型.md)（UI 哨兵批结项即本项到期由来）。
- 基线文档：07-内存治理方案 §3.3（bullet/判别方法）/ §4.1 应用层 30s 节律 / §10 P1 表 P1-7 行 / F5 行。