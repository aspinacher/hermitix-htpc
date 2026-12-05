# M6-e 音乐播放后端批派工要点（AudioOutput 真播出 + 传输面接线）

> 批次定位：M6-e = music 域播放后端增量批（域批次序：M6 music[a/b/c/d 已收官] / M6-e 播放后端；与 06 卷里程碑异轨）。唯一事实来源：本文件 + .task-memory/fusion-refactor.md。

## 1. 批次由与边界

- 现状（源码实证）：hermitix-music/src/player.rs 已交付传输面全家桶——stream_link（presign JSON 直链）/link_needs_renew/RenewDecision/offline_cache_task/DurationProbe（含 NoopProbe）/LRC 解析与同步/歌词缓存；AudioOutput trait 仅 2 方法（output_devices/select_output_device）且 FakeOutput 是唯一实现（B1 纪律：本 crate 禁引音频依赖，真实现归 app 层后端）。UI 播放按钮恒 disabled + 态行明示（M6-e 接线后摘除）。
- 本批=app 层实现真后端（设备枚举/切换 + 音频播出 + 起停/进度查询最小传输面）并把 UI disabled 态摘除、play_disabled_hint 退场。
- 不在本批：MUS-16 位完美高精度（Q3 已终签裁剪，仅 AudioExclusiveGuard 插桩点）；跨域 Guard 真裁决（归 app/guard 层，F12）；歌词 UI 完善（LRC 解析已就绪，渲染归后续 UI 小批）。

## 2. 方案比选（三选一，建议 A）

| 案 | 做法 | 收益 | 代价/风险 |
|---|---|---|---|
| A（建议）| app 层 spawn mpv.exe 子进程加 JSON IPC（media player 同范式，hermitix-media 已生产验证）| 零新依赖；域纪律 B1 不破；media 资产可参照；切设备=重建子进程加 seek 续播（SC-09 三秒内）| 需处理子进程生命周期与退出码；mpv 音频设备枚举法与 WASAPI 命名映射 |
| B | app 层 rodio 加 cpal | 纯 Rust、设备枚举原生 | 两个新依赖（fetch/体积/维护面）；cpal Windows WASAPI 后端与 GTK 主线程模型需验证 |
| C | windows-rs WASAPI 直编 | 设备/独占态最贴 MUS-16 插桩 | 平台绑定深、单人不可维护（违反 02 选型三检验第一条）|

裁决建议=A（沿用 B1 纪律与 media 先例；若无 mpv 可用降级 B 另立小批）。

## 3. 施工面预测（A 案）

| 文件 | 动作 |
|---|---|
| app/src/music_backend.rs（新）| MpvAudioOutput：impl AudioOutput（output_devices=mpv 音频设备枚举映射 AudioDevice；select=重启子进程加 seek 续播）加起停/进度最小传输（play/pause/stop/position_seconds）；FakeOutput 保留给无 mpv 环境冒烟 |
| app/src/music.rs | 桥注入真后端（mpv 可用判定用 doctor 同源检测；不可用=UI 态行明示本机无 mpv 播放不可用而非假播放）加请求族扩展预测 Play/Pause/Seek 最小集 |
| crates/hermitix-ui/src/music.rs | 摘 play_disabled_hint 态行与按钮 disabled（改为真接线）；播放失败显式反馈 |

## 4. 返工红线

1. 禁假播放：mpv 不可用或未连线时按钮 disabled 加态行明示，禁无声空转；
2. 域零音频依赖：hermitix-music Cargo.toml 不得新增任何音频或播放依赖（B1）；
3. 切设备三秒内同进度续播（SC-09）：重启子进程加减断点 seek，实现方保证；
4. BackgroundAudioSession 收敛 app 层（F12）：后端不持跨域会话，只发 Guard 插桩意图；
5. presign 流经 net::download（B1 全域唯一下载）：mpv 只吃本地落盘文件或 presign 直链二选一，禁第二套下载；
6. 子进程生命周期：域切换或退出必须 kill（media player 收编先例），禁孤儿进程。

## 5. 验收判据

- hermitix-music/app/hermitix-ui 测试全绿（新增用例：设备枚举映射、切设备续播 seek、无 mpv 降级显式、起停状态机）；fmt clean；clippy -D warnings 零告警；xtask conflicts 10/10；独立四门禁加双文档门禁。
- 回填四件：00 §10.4 机校、§10.5 执行状态块、本档案、CHANGELOG。

## 6. 施工第一批登记（2026-12-06，方案 A；L1~L3）

- 落盘：app/src/music_backend.rs（312 行新建）+ main.rs 挂载（cfa(all(music,media))）+ hermitix-media/src/player.rs 的 parse_av 开放 pub（唯一真相复用）。
- 偏差与修复记录：①M6-d 遗留 sqlx 错误 user_message 编译缺陷（full 组合首编暴露）——「cargo check 不带 feature」与 default(standard) 都编不到 music 模块，**music 特性的编译验证此前是空档**，本批补验并修复；②main.rs 挂载时误将 mod music 的 cfg 吞并（doctor 红），已恢复；③测试进程占窝致 link.exe 1104（PID 实证+清除）。
- 判据：Rust 六门禁全绿（test 1043 passed 0 failed）+五门禁全绿；新增 4 单测全绿。
- 第二批（待派）：UI 摘 play_disabled_hint 与按钮 disabled + MusicRequest Play/Pause/Stop 最小族 + 桥接 MpvMusicSession（stream_link→presign→起播）+ 真机走查（mpv 播出、切设备三秒内续播、优雅退出无爆音）。

## 7. 第二批收官（2026-12-06）

- UI+桥接线完成（见上登记）；真机走查待排（与 learn 真机回归同批，远程机/真机恢复后）。
- 本批 M6-e 主体收官（后端+传输+v1 设备选择）；后续小批：热切换设备、位完美插桩联动、歌词渲染 UI。
