# 交接文档：hermitix-ui 逐文件审计开局（D-UI-01 媒体键会话登记握手）

日期：2026-12-05｜批次：ui 打磨轮（「逐项打磨」指令链第 15 轮开局）｜状态：D-UI-01 已修已提交，全域审计进行中

## 1. 任务目标

「逐项打磨」指令链剩余最大未审实体 hermitix-ui（16 文件 10861 行；此前只被功能批次触碰、从未逐文件精读）。本回合完成全域通读 + 缺陷模式机扫，修复命中缺陷，余下未读局部登记交接。判据沿用已收敛缺陷分类学：panic 面 / 算术与转换 / 状态机守卫 / 写口校验 / 静默数据损坏链 / 无界增长 / 注释与代码不符。

## 2. 完成范围（本回合已通读部分）

- 已通读判净：reader.rs（2571 行全量：纯函数层 typography/turn_page/page_percent/split_segments/normalize + ReaderPage 状态机翻页/跳页/书签/跟读/面板单开/媒体键分发 + GTK 装配要点）、login.rs（908 行：纯函数族 validate/server_option_label/candidate_at + 发现区装配）、parental.rs（681 行：状态机 attempt_unlock/save/lock + 四键信号接线）、storage_status.rs（335 行：/health 派生域行 + 探测失败显式化）、theme.rs（538 行：三色板/CSS 令牌/ThemeController 单提供者）、media.rs（1340 行：选择态机 suppress/两步确认/目标下拉/选中计数）、learn.rs（472 行：纯函数族 + 无桥显式未接线）、media_key.rs（320 行：纯映射层 + Windows FFI 会话生命周期）、pages.rs（注册表+resolve_start_domain，上批已修）、shell.rs/app.rs/log_panel.rs（上批 Q1 批次已随修随读）。
- **D-UI-01（媒体键会话 Drop 竞态，已修）**：`win::MediaKeySession::start` spawn 消息泵线程后立即返回，而线程内 `GetCurrentThreadId → tid.store` 与主线程无同步——`connect_unmap` 触发的 Drop 若早于注册完成（tid 读 0），Drop 跳过 `PostThreadMessageW(WM_QUIT)` 后无条件 `join`，线程阻塞在 `GetMessageW` 消息泵上→**主线程 join 永久挂起**（阅读器窗隐藏/关闭即触发路径）。修法=登记握手：线程存 tid 后经 `std::sync::mpsc::sync_channel` 回传完成信号，`start` 返回前必收（spawn 成功后闭包无提前返回路径，recv 必完成；发送端已崩=线程已死、join 立即返回，不引入新挂死面）；Drop 的 tid==0 兜底降级为纯病态防御并注释说明语义变化。
- 新增回归 `media_key_session_registers_before_return`（windows 门控；真起钩线程+真停，断言 `start` 返回时 tid 已登记）。

## 3. 关键改动与决策

- **修线程生命周期不同步，而非给 join 加超时**：加超时会把挂起转成泄漏线程（钩子仍装、CTX 仍占），握手从构造上消除窗口——start 不返回则 Drop 不可发生。
- **回归测试真起真停**：交互桌面 `SetWindowsHookExW` 成功走完整生命周期；无桌面会话（CI/服务态）装钩失败走线程自退路径——两态都必须立即干净返回，与 D-UI-01 的两条退出路径对应。

## 4. 验证方式及结果

- 红态闭环：临时摘除握手 + 线程体首行插 50ms sleep（令竞态确定性复现）→ 测试进程**挂起**（join 无 WM_QUIT 可达，即 D-UI-01 本体）→ 复原复绿（8/8 media_key 测试过）。
- 六门禁：fmt clean；clippy workspace --all-targets 0 告警；workspace 测试 1059/0（ui 86→87，+1 新回归）；xtask 40/40；conflicts 11/11；check_docs/audit_trace PASS（本篇交接 +1 篇）。
- 冒烟（隔离数据目录）：模式 1 全链 smoke-ok（media_key 改动不触冒烟路径——钩子仅阅读器沉浸窗可见期安装，单测先行覆盖）。

## 5. 已知限制或风险

- 本轮审计其余文件（media.rs 装配层 281-636/760-1090、reader.rs build/wire 760-1122、shell.rs 导航以外区段、preferences.rs、server_settings.rs、lib.rs、error.rs）已扫模式但未逐行深读——下一回合续读。
- 媒体键钩子仅在交互桌面可装；无桌面环境（服务态运行）自动退化为边缘/键盘两输入面（设计既定，非缺陷）。

## 6. 未完成事项

- hermitix-ui 逐文件审计续读（装配层/GTK 接线层）。
- 其余成员域审计面已全部收官（net/lobby/core/media/vision/learn/music/book/xtask/app/scripts-CI/server），ui 为最后一域。
- W4+ rusqlite 重写批、size-gate standard/full 上限校准等既有剩项不变。

## 7. 后续接手所需上下文

- 关键文件：`hermitix-htpc/crates/hermitix-ui/src/media_key.rs`（win::MediaKeySession start/Drop + 登记握手 + windows 门控回归）。
- 测试基线：ui 87 lib（media_key 8）+ workspace 1059/0。
- 复现红态方法：摘 `ready_rx.recv()` + 线程体首行 sleep(50ms) → 跑 `media_key_session_registers_before_return` 必挂起（须带超时跑，防误判死锁）。
