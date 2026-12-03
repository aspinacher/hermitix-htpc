# ws 命令通道有界化 + 降级观测接线（P1-1）交接

> 批次：P1-1（内存治理 P1 队列第 1 项，P1 表收官项）｜日期：2026-12-03｜状态：收官

## 1. 任务目标

销项 07-内存治理方案 §3.3「无界积压」行 P1-1：ws 命令通道
`mpsc::unbounded_channel`（写端阻塞于僵死 TCP 时无界积压）→ 有界 +
慢速消费降级（丢弃最旧 + 事件告知上层补拉兜底），并使降级事件在
lobby 同步主循环真实消费（防悬空事件半成品）。

## 2. 完成范围

**net 半边（`crates/hermitix-net/src/ws.rs`）**——

- 新增有界 drop-oldest 队列 `CmdQueue`（`buf: Mutex<VecDeque<Value>>`
  + `dropped: AtomicUsize` + `closed: AtomicBool` + `Notify`），替代
  原 `mpsc::unbounded_channel`；`CMD_CHANNEL_CAP = 256`。
  - `push`：满队 `pop_front()` 丢最旧 + `dropped` 计数；**同步入队
    永不阻塞**——LWW outbox 语义下最新态胜出，被弃最旧帧由上层补
    pull 兜底；
  - `next`：**存量优先 + 迟唤醒**（先建 `notified()` 并 pin、查存量、
    再 await）——`notify_one` 仅存 1 个许可，纯 await 会漏掉「push
    发生在 notified 创建与 await 之间」的帧；
  - `close`：会话退出置位 + `notify_waiters` 兜底唤醒；`is_closed`
    供 `send_frame` 保持旧的 `Aborted` 语义；`take_dropped` 供消费
    者转事件；纯数据结构（不持事件通道），可脱离网络单测。
- `WsShared.cmd_tx: mpsc::UnboundedSender` → `cmd: Arc<CmdQueue>`；
  `send_frame` 改判 `is_closed` → `Aborted`，否则 push 返 Ok。
- `supervise` 形参 `mut cmd_rx` → `cmd: Arc<CmdQueue>`；每轮循环
  顶部 `take_dropped() > 0` → 发 `WsEvent::CommandDropped { dropped }`
  （正常路径零开销：swap 原子读）；cmd 分支改 `cmd.next()`。
- **删冗余关闭路径**：原「`cmd_rx.recv() → None`（句柄 Drop）→
  收尾退出」分支删除——句柄 Drop 已走 `shutdown` Notify 取消分支
  （`biased` 优先），语义等价；`supervise` 退出后补 `cmd.close()`。
- 新增 `WsEvent::CommandDropped { dropped: usize }`（模块 doc 同步
  记 P1-1 段）。

**lobby 半边（`crates/hermitix-lobby/src/sync/mod.rs`，本轮补的
消费接线）**——

- 原事件消费为内联 `match ev`（`Push → Trigger` / `Failed → 重建` /
  `_ => {}`）→ 提取**可测接缝** `ws_event_action(ev) → WsEventAction`
  （`Trigger` / `Failed(msg)` / `Ignore`，derive Debug+PartialEq）；
  `CommandDropped` 与 `Push` 同映射 `Trigger`——被弃最旧帧的服务端
  最新态由游标 pull 补回（LWW：最新态胜出），零额外状态。
- 主循环消费块改用接缝；事件轮询注释同步更新。

**测试**：net 3 新（`cmd_queue_full_drops_oldest_and_counts` /
`cmd_queue_next_wakes_on_late_push` /
`cmd_queue_close_rejects_further_push`）；lobby 1 新
（`ws_event_action_maps_dropped_to_trigger`，四断言：Push/降级/
Failed/自愈类 Ignore）。

**文档**：07 §3.3 bullet 改已落地 + P1-1 表行 + F5 行收口；本交接。

## 3. 关键改动与决策

- **自造队列而非 `channel(256)`**：tokio mpsc 发送侧无淘汰原语——
  满队时 `send().await` 阻塞或 `try_send` 失败；`send_frame` 是同
  步写方（GTK 线程直调），阻塞即卡 UI、失败即把「坏 TCP 丢帧」的
  降级责任推给每个调用方。drop-oldest 队列把降级收在 net 内：永
  不阻塞、永不失败，丢帧以计数事件告知。
- **drop-oldest 而非 drop-newest**：outbox 语义为 LWW（last-write-
  wins），最新帧最有价值；旧帧可由服务端游标 pull 覆盖补回。
- **迟唤醒范式**：`Notify` 天然竞态（push 与 await 之间）以「先
  pin notified、查存量、再 await」消解——存量优先路径即时返回，
  await 路径由通知兜底，两个方向都不丢帧
  （`cmd_queue_next_wakes_on_late_push` 双断言把关）。
- **关闭路径合并**：原 unbounded 通道的「recv → None」是句柄 Drop
  的关闭信号；新队列关闭由 `shutdown Notify` 取消分支（本就存在
  且 biased 优先）继任，删除该分支减少一条路径而非改变语义，
  `send_frame` 的 `Aborted` 返回值保持不变（`is_closed` 判）。
- **接缝提取而非内联加臂**：直接往 `_ => {}` 前加一条
  `CommandDropped` 臂也能跑，但内联块不可单测；提取
  `ws_event_action` 后四类事件映射全部有断言把关（防以后新增事
  件变体被野生分支静默吞掉——本轮三处红链探针即证此点）。
- **`CMD_CHANNEL_CAP=256` 为内存护栏常量**（与事件通道
  `channel(256)`、`RAW_STREAM_CHUNK_BYTES`、P1-5 的
  `TERMINAL_SNAPSHOT_CAP` 同风格）——反硬编码纪律针对业务配置/
  数据/阈值，护栏常量按项目既有先例保持代码内私有常量。
- **红链证伪（五处断言全红后复原复绿）**：
  ①（net，上轮）停 drop-oldest → 封顶断言红；②（net，上轮）停
  close 拒收 → `send_frame` 死会话不收红；③（本轮）去
  CommandDropped 臂 → 降级断言红（Ignore≠Trigger）；
  ④（本轮）Failed 臂改 Ignore → 终态断言红；⑤（本轮）野生分支
  改 Trigger → 自愈类 Ignore 断言红。

## 4. 验证方式及结果

- `cargo test -p hermitix-net`：**全绿**（lib 73 含 3 新 + s15 门
  2 + resume 12 + envelope 16 + ws 5 = 108 通过 0 失败）。
- `cargo test -p hermitix-lobby`：lib **118** 含 1 新接缝回归，
  0 失败。
- `cargo fmt --all -- --check` 净；`cargo clippy -p hermitix-lobby
  -p hermitix-net --all-targets` **0 告警**。
- 红链证伪五处（见 §3，先红后复原复绿）。
- 门禁（随后）：workspace 测试 / xtask conflicts / check_docs /
  audit_trace / 冒烟两段式。

## 5. 已知限制或风险

- cap=256 下的极端过载（僵死 TCP + 写洪水）仍会丢最旧帧——兜底
  依赖 sync 主循环收到 `CommandDropped` 后触发一轮游标 pull；若
  未来出现非 lobby 的 ws 消费者（设置页状态/通知中心），须自行
  消费该事件或至少保持野生分支不误判。
- `WsEventAction` 接缝只覆盖 lobby 一处消费方；net 内部事件语义
  （Connected 等自愈类）不变。
- 真机回归（僵死 TCP 模拟过载 → 丢帧计数 → 补拉数据一致）未上
  真机列表，归入后续真机队列。
- ws 队列长度埋点（07 §3.3「判别方法」所列）**已销项 2026-12-03（P1-7）**：net gauge 原语 + lobby 采样接缝已落地（深度/累计丢帧，≈30s 节律日志）；因生产 app 未启动 sync 引擎，UI 接入仍挂引擎生产接线，见同目录 [ws队列长度埋点.md](ws队列长度埋点.md)。

## 6. 未完成事项

- P1-6 泄漏哨兵原型（RSS 斜率检测 + 优雅重启）为 P1 表收尾后
  的新队列项，原位未动。
- 真机僵死 TCP 过载 + 补拉一致性回归（见 §5）。
- 其余挂起项同 P1-5 交接文档：media presign 直传文件流变体
  （C-3 阻塞）、Java 全流式化（D38 架构债）、W4+ rusqlite 重写批、
  C-3/C-4（阻塞真实 MySQL 实测环境）。

## 7. 后续接手所需上下文

- net 侧全景：`crates/hermitix-net/src/ws.rs` `CmdQueue` 结构体
  doc + 模块 doc P1-1 段；`WsHandle::send_frame`/`SyncWsClient::
  connect`/`supervise` 三处接线点（P1-7 增补：`WsHandle::cmd_queue_len`/
  `dropped_total` gauge 原语 + `dropped`/`dropped_total` 双计数）。
- lobby 消费侧：`crates/hermitix-lobby/src/sync/mod.rs`
  `ws_event_action` 接缝 + 主循环事件轮询块（注释含映射口径）。
- 基线文档：07-内存治理方案 §3.3/P1 表/F5 行（P1-1 已标注收官）；
  同批上文：下载任务表有界化.md（P1-5）、ROM扫描crc32流式化.md
  （P1-3）。