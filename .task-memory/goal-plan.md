# 目标规划 · 重构收官治理（2026-12-07 起，goal-f687b84a）

目标：按照方案和原型设计重构当前项目；研发阶段错误设计/实现直接重构；正反案例都要验证；
持续打磨功能点；**禁止使用任何临时脚本**；做好规划治理。

## 纪律口径（本目标专用）

1. **禁临时脚本**：一次性 .bat/.ps1/.sh 随用随随不得留存于 .tmp/ 之外；可重复执行的验证/回归
   必须晋升为受治理资产（.task-memory/sec-reg/ + README 登记口径），或进仓库正式 scripts/ 目录。
2. **正反案例**：每个功能点交付=正例（主路径断言）+ 反例（非法输入/越权/不存在 至少各一条），
   单测覆盖纯函数，真机覆盖端点口径（dev01 冒烟资产）。
3. **先核验后动手**：域函数/端点以源码与真机 routes 为据，禁凭文档注释假设（12-07 M7-h 教训）。
4. **四拍节律**：每关行动→检查→反思→登记，登记落 .task-memory/fusion-refactor.md。
5. **门禁不全绿不提交**：六门禁（doctor/fmt-check/clippy/conflicts/test/skip-gated）+ 文档五门禁。

## 本轮进展（2026-12-09 goal-21b39e1c 第 1 轮）

- MED 播放链路装配序①落地：条目行「播放」chip + 工具区「停止」chip 打通域层 play_media；
  会话归 app 组装层（对 T7b 蓝图初稿的架构纠正，附证三条）；单会话纪律 + 显式停止齐备。
- 方案落盘 docs/方案文档/系统架构/媒体播放链路接线方案-2026-12-09.md；T7b §十七 已回写。
- 连带修复既有缺陷两处：reader 孤儿 doc-comment 致 rustfmt 无法解析（归位）、R8 OS 临时目录违规 2 条
  （改走 hermitix_core::tmp::unique）。
- 终态：workspace 1073/0 · fmt ✅ · clippy -D warnings ✅ · conflicts 11/11 PASS ·
  check_docs PASS 279 篇 · check_t3_coverage PASS · 源码 rs>800 仍 3 件（无新增）。

## 剩余项清单（按序推进）

| # | 事项 | 性质 | 状态 |
|---|---|---|---|
| 1 | book 域写口真机往返（上传临时书→进度 PUT/GET→自清理；book-smoke SKIP→PASS） | 正反验证补口 | **已完成**（PASS=7 FAIL=0） |
| 2 | Q1：标签名分隔符服务端是否也拒（防破坏聚合列） | **待用户终裁** | 挂起 |
| 3 | Q2：404/403 口径三案（缺陷清单第 5 节） | **待用户终裁** | 挂起 |
| 4 | office 域冒烟 | 阻塞（端点未注册，契约实证 planned） | 挂起 |
| 5 | 客户端持续打磨（按反馈/走查滚动） | 持续 | 常驻 |
| 6 | MED 播放链路装配序①（播放入口接线） | 功能接线 | **已完成 2026-12-09**（行级播放+停止 chip；会话归 app 层；1073/0 全门禁绿） |
| 7 | MED 播放链路②（presign 到期看门狗 + 续播起点 last_position→start_secs） | 功能接线 | **已完成 2026-12-09**（域层 renew_if_needed tick 语义 + mpv loadfile replace 真换链 + resume_start_secs 判据；1077/0 全门禁绿） |
| 8 | MED 播放链路③（控制条 速度/音轨/章节 + auto_skip） | 功能接线 | 待做（蓝图 T7b §十七 ③） |
| 9 | MED 播放真机验证（本机无 mpv → mpv 拉起/停止判据未销） | 真机补口 | **阻塞于环境**（Q-P1） |
| 10 | play 端点 mockito 契约回归（404→显式失败，N3） | 正反验证补口 | 待做 |
| 11 | MED 播放链路③（控制条 速度/音轨/跳过片头 + auto_skip） | 功能接线 | **已完成 2026-12-09**（域层 speed_levels+auto_skip + app 1s 轮询 + UI 控制行；1083/0 全门禁绿；章节=跳过点跳转待 chapters 端点，登记 Q-P7/Q-P8） |
| 12 | play 端点 mockito 契约回归 + 续播进度上报（record_playback + 30s/暂停/退出节流） | 正反验证/功能接线 | **已完成 2026-12-09**（N3 契约 4 例 + 15s 心跳/退出·seek 终报；顺带修正 net 信封路由既有缺陷；1090/0 全门禁绿；口径差异登记 Q-P9） |
| 13 | 视频域暂停控制 + 暂停终报（销 Q-P10） | 功能接线 | **已完成 2026-12-09**（域层 set_paused JSON IPC + app 暂停终报/心跳跳过 + UI 两钮互斥置灰；1094/0 全门禁绿；待真机销项） |
| 14 | 播放进度本地补报队列（销 Q-P11） | 功能接线 | **已全部销项 2026-12-09**（㉖轮机制侧：迁移 0003 独立表 + 仓储 + record_playback_or_queue 失败入队；㉗轮 Q-P40 重放器：域层 replay_pending_playback + app 启动即补报 + tick 顺带补报；1156/0；真机链路待验） |
| 15 | P7 媒体详情页是否新建（入口最终落点 + 章节列表前置） | 决策 | 待用户裁决（Q-P3/Q-P7 收口前置） |
| 16 | R4b 验收总表节流口径回写（30s→15s，销 Q-P9） | 文档治理 | **已完成 2026-12-09**（FM-MED-04 回写 ≤15s + 就地口径注；改前逐字重读全文 96 行） |
| 17 | 播放器窗口 + 空格键/±10s 快退快进 + OSD 全量控件（销 Q-P12） | 功能接线 | 待做（依赖播放器窗口立项） |
| 18 | P7 媒体详情页：形态裁决（独立 Window vs 壳层新路由页）+ 四 Tab 端点缺口 | 决策 + 服务端 | **待用户裁决 Q-P13**；数据面契约回归已备（4 例）；chapters/versions/书签端点需服务端 |
| 19 | Q-P1 验证前置机器化（doctor 报 mpv/GTK 状态） | 工具治理 | **已完成 2026-12-09**（doctor 第六项：GTK4 版本 + mpv 覆盖/PATH 事实；mpv 缺失 WARN 非判红；xtask 44/0） |
| 20 | 播放器页数据面（位置查询 + ±10s 相对跳转 + 时间文案） | 功能接线 | **已完成 2026-12-09**（域层 seek_relative_target + app 两请求族 + UI 1s tick/±10s 钮/时间标签；1101/0） |
| 21 | 域内多页机制：类型层与纯判据（core router + last_route 键 + 路由恢复判据） | 协议落地 | **已完成 2026-12-09**（Q-P13 订正为方案已定：05 §1.2~§1.4；core router 6 路由 + 8 单测、last_route 键 + 1 单测、ui 恢复判据 + 1 单测；1111/0） |
| 22 | 壳层装配批：域路由注册表 + 每域独立页栈 + 域内路由落盘回调 | 功能接线 | **已完成 2026-12-09**（每域独立页栈 + 注册表单装配点 + 导航二分 + last_route 落盘；main.rs 310→243 行修 R5；1114/0） |
| 23 | 启动恢复消费 last_route（域内路由落页） | 功能接线 | **已完成 2026-12-09**（show_start_page(domain, route) 双粒度依次恢复；app 读 last_route 传入） |
| 24 | 播放器页 UI（media.player：画面占位/真数据进度条/控制行/位置 tick） | 功能接线 | **已完成 2026-12-09**（ui/media/player.rs 新增；控制行按原型从媒体库页迁入；播放成功经导航共享槽切页；1116/0） |
| 25 | mpv property 读取通道（缓冲段 + 点进度条跳转） | 功能接线 | **已完成 2026-12-09**（域层 property.rs + get_property 3s 超时 + app 降频 5s 读 + UI 叠放缓冲段/GestureClick 跳转；判据落 core；1122/0；Q-P16 机制侧销项，章节标记待 Q-P7） |
| 26 | 键盘合同接入播放器页（Q-P15，与 Q-P18 返回语义一并定） | 功能接线 | **已完成 2026-12-09**（Q-P15/Q-P18 订正为方案已定：F4:41+F5 §7.7+F3:69+用户文档02:33 四处一致；接空格/←→/1-9/Esc 四组有能力键位；其余 6 组登记 Q-P21；1124/0） |
| 27 | P7 元数据页（media.detail：实体+元数据部分） | 功能接线 | **已完成 2026-12-09**（ui/media/detail.rs 新增；共享事件通道补同域多页广播；四 Tab/收藏/标记不渲染；1126/0；Q-P22 入口 IA 新登记） |
| 28 | media 域剩余三页（media.transcode / media.history / media.downloads） | 功能接线 | **部分完成 2026-12-09**：transcode + history **已做**（Q-P25 域内页入口 IA 新登记）；**downloads 未做** → **Q-P23 跨域架构专项**（engine 列表 API + app 层全局共享 engine） |
| 29 | Q-P23 下载页专项（net engine 列表 API + app 全局共享 engine → 统一队列 → 再落下载页） | 架构 + 功能接线 | **已完成 2026-12-09**（能力侧：net snapshot API + app 进程级单例 engine，vision/reader 归一；UI 侧⑰轮落下载队列页：队列列表/暂停恢复取消/进行中计数/2s 轮询；1135/0；Q-P26 订正销项→落 media 域内页） |
| 31 | Q-P28 + Q-P29 合并：engine 另存任务标题与参数（供真实标题 + 失败续传，禁持久化 url） | 架构 + 功能接线 | **已完成 2026-12-09**（标题进 DownloadTask 随快照展示；续传=engine 侧重提交同 id，上层零参数；Q-P30「打开」动作新登记） |
| 33 | 下载任务「发起」路径（媒体库行级「下载」→ 取 presign → 提交任务，标题随任务带） | 功能接线 | **已完成 2026-12-09**（presign 直链不拼 token；文件名=id+format（标题不入路径，防目录穿越）；目录 cache/media/；标题取基线同源；1138/0；Q-P31 文件名冲突待裁决；**Q-P32 chip 分名⑱轮已落**） |
| 34 | Q-P27 限速运行时可改（engine 增「改限速」API + 限速值归 core 配置层持久化） | 架构 + 功能接线 | **已全部销项 2026-12-09**（能力侧⑳轮：net Atomic 化 + 存量不清零 + core `[network] bandwidth_limit_kbps` 持久化 + app 请求族与回滚；UI 侧㉑轮：下载页限速卡 0~20 MB/s + 文案即时更新 + 500ms 去抖 + 回填回显）——**此前「Q-P33 滑杆 UI 待做」为登记漂移，⑯轮已订正** |
| 35 | Q-P33 限速滑杆 UI（GTK4 Scale + 即时生效 + 回显当前值 + 0=不限速） | 功能接线 | **已完成 2026-12-09**（下载页限速卡 0~20 MB/s + 文案即时更新 + 500ms 去抖 + 回填回显实际值；core 换算判据；1142/0） |
| 36 | Q-P31 文件名冲突处置（带任务 id 后缀 or 拒绝重下 —— 取舍待裁决） | 语义取舍 | **㊹轮拆分裁定**：**Q-P31a（并发安全·已落）** 同条目**进行中**重复发起 → 双 worker 竞写同一 `.part`/`.part.meta`（域层注释已明写）→ **落**：core 判据 `download_dedup_hit`（进行中=排队/运行/**暂停**，终态不判重；判重键=media_id，禁标题弱键）+ net 引擎任务/快照带 `media_id` + media 请求携带 + app 入队前查快照 → **拒绝重复入队 + 显式回显**（任务 id + 状态）；1181/0；**真机待验**。**Q-P31b（㊽轮再拆分）**：**Q-P31b-1（数据安全底线·已落）** 下载**不得覆盖**既有已完成文件（缺陷取证：`net/download/ops.rs` 下载完成处 `if try_exists(&dest) { remove_file(&dest) }` → **静默删除用户文件**（数据丢失级））→ **三层落**：net 引擎目标存在 → **不删除**、显式 `AttemptOutcome::Failed`（含路径，兜底含竞态）+ core `download_target_exists_message`（含「不覆盖」+ 路径 + 处置指引）+ app `start_download` 发起前探测 → 显式拒绝（避免白下载一遍才失败）；**续传不受影响**（续传时 dest 不存在，只有 `.part`/`.part.meta`）；1184/0；**真机待验**。**Q-P31b-2（产品语义·待裁决）** 是否**允许并存重下** → A 文件名带任务 id 后缀（并存新文件；可修复损坏文件）· B 拒绝 → **倾向 A**；本轮**禁自定**自动改名（提示交用户重命名/删除） |
| 37 | Q-P21 键位缺口能力补齐（域层 set_volume + mpv fullscreen 命令） | 功能接线 | **能力侧已完成 2026-12-09**（音量/静音/全屏：域层 mpv 命令 + 状态自持 + 纯函数判据 + app 请求族；1143/0）；**Q-P35 键位接入 UI 留下一轮**；余下三组（C 字幕/S 截图/JKL）仍无能力 |
| 38 | Q-P35 播放器页键位接入（↑↓ 音量 / M 静音 / F 全屏 + 音量/静音态回显 UI） | 功能接线 | **已完成 2026-12-09**（core 键位映射扩四组 + 结构化事件 AudioState + 音量只读标签；app 拆 audio.rs；1144/0；Q-P36 全屏态回显 + Q-P37 音量滑杆新登记） |
| 39 | Q-P36 客户端全屏态回显（mpv 侧回读 fullscreen property + 事件流） | 架构 + 功能接线 | **能力侧已完成 2026-12-09**（域层 parse_fullscreen + fullscreen_state 回读3次重试 + app 回传 FullscreenState + UI 只读标签；1146/0；真机回读行为待验；Q-P38 事件流新登记） |
| 40 | Q-P38 mpv property-change 事件流（扩 stdout 分流器 → fullscreen 等 property 变化即推送） | 架构 + 功能接线 | **能力侧已完成 2026-12-09**（分类器 PropertyChange 形态 + 按名槽 + 读线程分流 + 会话启动订阅 + 事件优先/轮询兜底；1148/0；Q-P39 换链后订阅有效性新登记） |
| 41 | Q-P40 补报重放器（扫待补报 → 重打 /api/playback/record → 成功删/失败 attempts+1） | 功能接线 | **已完成 2026-12-09**（域层 replay_pending_playback + app 启动即补报 + tick 顺带补报；1156/0；真机链路待验；Q-P41 补报顺序新登记） |
| 42 | Q-P37 / Q-P42 播放器页音量滑杆 | 功能接线 | **㊻轮已落（形态增强项·非原型要求）**：core `audio.rs`（`volume_from_slider` 四舍五入+钳制+非有限兜底 / `slider_from_volume` + 1 单测）+ UI 请求 `SetVolume{u8}` + 播放器页 `Scale` 滑杆（0~100 步长 1）+ **去抖**（静默 ≥300ms 由既有位置 tick 冲刷，**不新增常驻定时器**）+ **回填护栏** `volume_sync`（防请求回环）+ app `audio::set_volume`（绝对值，命令即事实，回 `AudioState` 真值）；1183/0；**诚实登记**：**原型 P8 无音量控件**、方案只规定「音量」位未规定形态 → 滑杆属**方案未规定的形态增强**（在「持续打磨功能点」目标授权下由本会话判断落地，**未获用户裁决**）；若要求严格贴原型 → **可撤回**（改动面小：UI 5 处 + app 2 处 + core 1 文件，core 判据可保留复用）；**真机待验**（本机无 mpv） |
| 43 | Q-P21-C「C 字幕开关/循环」（字幕可见性开关 + 轨数回显） | 功能接线 | **已完成 2026-12-09**（域层 player/subtitle.rs + mpv set sub-visibility/cycle sub + 回读 + 结构化事件 + 只读字幕标签；1160/0；真机效果待验） |
| 44 | Q-P43 OSD 顶部控制栏（卷F4:36 顶部栏：返回/标题/章节/音轨/字幕/画质/影院/更多） | 功能接线 | **已完成 2026-12-09**（ui/media/player_topbar.rs：5 有能力元素 + 更多菜单 3 置灰项 + core 3s 自动隐藏判据 + 复用 1s tick + PlaybackTitle 结构化事件；1162/0；真机观感待验；Q-P44/Q-P45 新登记） |
| 45 | Q-P44「更多」菜单置灰项启用（章节/画质/影院能力到位即启用） | 功能接线 | 待做（依赖服务端端点 / mpv 画质命令面 / MED-18） |
| 46 | Q-P45「缓冲」强制常显判据（cache_secs ≠ 正在缓冲） | 功能接线 | **已完成 2026-12-09**（核出 mpv `paused-for-cache` 官方 property → 域层 player/buffering.rs + app 并入 5s 降频窗口同批次读 + PlaybackState.buffering 结构化字段 + 顶部栏强制常显；1165/0；真机效果待验） |
| 47 | Q-P21-S「S 截图」（mpv screenshot-to-file → 文件真出现才报成功 → 回路径） | 功能接线 | **已完成 2026-12-09**（core 安全文件名判据 + 域层 player/screenshot.rs + app/media/screenshot.rs 轮询等文件 + UI 键位；1164/0；真机效果待验；Q-P46 含字幕 flags 新登记） |
| 48 | Q-P21-JKL「J/K/L 兼容键」（F4:41 未写语义） | 语义 + 功能接线 | **㉛轮已穷尽核查四处来源**（方案母册 F4:41/F5:94 · 用户手册 02:33 · 其他域约定 · mpv 官方默认绑定）**均无语义** → **升级用户裁决**（选项：①取消三键（倾向）②J/K/L=±5s/暂停 ③=±1s/暂停）；裁决前**不接**（禁假键位） |
| 49 | Q-P30 完成行「打开」动作（需客户端代开文件） | 架构 + 功能接线 | **㉛轮已定性 + ㊺轮拆分裁定**：代开 = **引入桌面集成**（进程外逃逸口 1→2）= 架构新增；方案既有口径（vision F4:49 / lobby F4:67）均为**文案引导** → **Q-P30a（本轮落·零架构新增）**：完成行**不代开**，只**诚实展示落盘路径** + 提示「请在文件管理器中查看」（core `download_done_hint` + net 快照带 `dest_path` + app 传递 + UI 完成态 caption 标签，**不加 Button** → 终态仍无假控件；1182/0；**真机待验**）；**Q-P30b/A2** 是否提供「打开所在目录」按钮（**新增逃逸口** + 平台差异）→ 待裁决（倾向不提供）；**Q-P30c/B** 是否由客户端代开文件（与 mpv 双播放冲突）→ 待裁决（倾向不代开） |
| 50 | Q-P32 两枚 chip 语义分名（下载=发起 / 队列=看队列） | 命名 | **⑱轮已落地**（历轮总结挂「待办」= **登记漂移**，㉛轮已订正销项） |
| 51 | Q-P14 mpv 一键安装入口 | 架构 + 功能接线 | **前半段已完成 2026-12-09**（mpv 缺失**常显**提示：core 文案+显隐判据 + app 启动探测一次 + PlayerAvailability 结构化事件 + 播放器页常显；1167/0）；**后半段「一键安装」未做**（装软件 = 进程外动作 + 需桌面/包管理器集成 = 架构新增）→ **Q-P48 待裁决** |
| 52 | Q-P49 mpv 画质运行时命令名（能力面已证存在；核实后可落三滑杆 + 分档记忆） | 外部事实核实 | 待核实（㉝轮已证**能力面存在**：mpv 默认键 1/2 调对比度、3/4 调亮度、7/8 调饱和度；参数 -100~100 默认 0；**仅当视频输出支持该调整时有效**；精确命令名 8 次外部核验未取到权威原文 → **禁猜，不落代码**） |
| 53 | Q-P24 转码取消（服务端 DELETE /api/transcode/{taskId} + 客户端按钮） | 架构 + 功能接线 | **已完成 2026-12-09**（服务端：cancelled 状态 + cancelById 原子 SQL + 强杀 ffmpeg + 清工作目录 + 404/403/幂等端点 + 3 契约测试；Rust cancel_remote + app 桥接 + UI 取消按钮 + core 可取消判据；服务端 35 tests / Rust 1168 全绿；真机行为待验） |
| 54 | Q-P17 P7 四 Tab 端点（服务端在本仓库 → 可端到端实现并构建验证） | 架构 + 功能接线 | **㉟轮已拆分裁定**（原整包=无人可推进）→ 四子项：**Q-P17a** 剧集列表（**㊼轮再拆分**：**Q-P17a-1 已落·零外部依赖** —— 媒体库 `type` 取值口径 `movie|tv`（`media_library.type` 列**早已存在**（V1 `VARCHAR(50) NULL`）→ 「区分电影/剧集」**不是新决策**而是**落实既有字段**；新增 `service/MediaLibraryTypes.java`（`parse` 严格：空→默认 movie、非法→抛并带可用值提示；`parseOrNull` 宽容：未命中→null）+ `createLibrary` 非法 → **400 显式失败** + **既有行 null 容忍（不崩/不迁移）** + `MediaLibraryTypesTest` 3 单测（**纯 ASCII**）；服务端 41 tests 全绿；**真机待验**）· **Q-P17a-2 受阻·需外部核实**：按 type **分流刮削** + **season/episode** 抽取 → 需 TMDB `/search/tv` 结果字段形态 + TV 详情端点形态（外部核验受阻）→ **禁猜字段名**（否则空元数据=假功能）→ **待权威来源**）· **Q-P17b** 版本列表（**㊶轮服务端+客户端函数 + ㊷轮 UI 入口已落 → 销项**：端点 `GET /api/media/{id}/versions` + `listByTmdbId` join + 3 契约测试 + `detail::list_versions` + 详情页「版本」Tab **置灰→可点**（点击=重新加载）+ 版本列表渲染（标题 + 副行「体积 · 分辨率 · 编码」+「当前」tag；空列表不渲染占位卡）+ core `media_version_subtitle`/`file_size_text` 判据；1179/0；形态=同影片多文件版本，**订正㊵轮「转码档位」倾向**；**真机待验**）· **Q-P17c** 章节列表（**㊿+2轮推进·路径 A 已落·零新增依赖**）：㊸轮裁定的阻塞点「需引入探测依赖（规则3）」→ **本轮核出依赖面远小**（服务端**已有** `ProcessBuilder` 外部二进制调用范式 + ffmpeg 路径 = **配置项 + PATH 查找** → ffprobe **同款可配** `probe.ffprobe` → **调用容器内既有二进制，不安装任何东西** → **规则 3 不触发**）→ **Q-P17c-A 已落**：新 `service/MediaProbeService.java`（`probe(objectKey)` ffprobe 进程 + **20s 超时** + 退出码检查 + S3 **内网**预签名直链输入 + **纯函数** `parseProbeJson(json)` 章节数组提取/字段容错/容器元数据解析）+ `ffprobePath()` 配置 + 端点 `GET /api/media/{id}/chapters`（条目 404；探测失败 → **503**；容器无章节 → 空列表；回包带 duration/width/height/codec） + `MediaProbeChaptersTest`（**3 tests 纯 ASCII**）；服务端 44 tests 全绿；**真机待验**（本机无 ffprobe）。**Q-P17c-B 已落·零外部依赖** —— 客户端四层闭合：media domain `MediaChaptersDto`/`MediaChapterDto` + `list_chapters`；core 新 `chapter.rs`（`chapter_time_text` **mm:ss** + `chapter_range_text` + 2 单测；**与书签 hh:mm:ss 口径分离**）；UI types `LoadChapters`/`PlayChapter{media_id,start_secs}`/`ChaptersLoaded`/`ChapterData`（字段全 Option）；UI detail 章节 Tab **置灰→可点** + `render_chapters`（`章节 N · 标题 · 00:00 - 00:18` + 「起播」钮，**起点缺失不渲染钮**）+ 详情就绪**自动**加载；app 新 `media/chapters.rs` + `play_media_item(..., start_secs_override: Option<i64>)`（**章节起播显式起点优先于续播起点**）；1193/0；**真机待验**。**Q-P17c-C① 已落·零迁移** —— 服务端章节探测**进程内 TTL 缓存**（**静态** `ConcurrentHashMap` key=S3 object key + `public record CacheEntry` + **纯函数** `isFresh(expiresAtMillis,nowMillis,ttlMillis)` + `invalidate/invalidateAll`；`probe()` = 查缓存→未命中则探测→写缓存，**只缓存成功**（失败不缓存→可重试；空章节=成功→缓存）；配置 `probe.cache-ttl-seconds` 默认 300、**0=禁用**；删除媒体条目时**先清缓存**再删对象）+ `MediaProbeCacheTest`（**2 tests 纯 ASCII**）；服务端 46 tests 全绿；**真机待验**。**Q-P17c-C②① 已落** —— 探测缓存**跨进程化**（两级：进程内 → **DB** → 探测 → 写 DB + 写进程内；DB 命中回填进程内；**DB 读写异常一律吞掉** → 缓存是优化不是前置）：**新增迁移 V7** `media_probe_cache`（object_key PK / payload TEXT / expires_at BIGINT / updated_at TIMESTAMP）+ model + mapper（findByKey/upsert/deleteExpired/deleteByKey，**注册进 `MediaMappers.ALL`**）+ XML（SQL 段 **CDATA**）+ `MediaProbeService` 注入 `DataAccess`/Jackson + media pom 加 `jackson-databind`（**仓库既有**，父 pom 托管 → 规则 3 不触发）+ 端点补 `c.data()` + `MediaProbeCacheMapperTest`（**3 tests 纯 ASCII**）+ `MediaMigrationTest` 版本断言 **V1~V7**；服务端 52 tests 全绿；**真机待验**。**Q-P17c-C②② 已落·零新增常驻资源** —— 探测缓存**过期 housekeeping**（惰性）：`probe()` 入口调 `cleanupExpiredEntries(now, ttl)` → **进程内 `removeIf` 全局剔除**过期项（此前**只清当前 key** → 其余永不清理 = 内存积累）+ **DB `deleteExpired` 按最小间隔节流**（`max(ttl, 60s)`；`AtomicLong LAST_DB_CLEANUP`；**禁**每次探测都全表 DELETE）+ **异常吞掉**（housekeeping 是 best effort）+ **纯函数** `cleanupDue(last, now, ttl)`；`MediaProbeHousekeepingTest`（**2 tests 纯 ASCII**：到期判据 / 最小间隔保护数据库）；服务端 54 tests 全绿；**真机待验**。**Q-P17c-C②（其余）** 路径 B（客户端 mpv `chapter-list`，需 property 名权威核实）。**Q-P17b-meta 已落·零迁移** —— `media_item` 六列（duration/width/height/codec_video/codec_audio/bitrate）**早已存在 + setter 齐备 + 无调用点** → 缺的是**写路径**（禁改表结构）：新增 mapper `updateProbeMeta` + XML `COALESCE(#{param}, 列)` **幂等局部更新**（**null = 不改，禁 null 覆盖已有值**）+ `ProbeResult` 增 `bitrate`（ffprobe `format=bit_rate`，容错）+ **章节端点探测成功后落库**（副作用范围 = 该条目自身元数据，用户已请求 → 可接受；**落库失败不阻断回包**；**禁**在扫描路径逐条探测拖慢扫描）+ `MediaProbeMetaMapperTest`（**3 tests 纯 ASCII**：六列落库 / null 不覆盖 / 未探测保持 NULL）；服务端 49 tests 全绿；**真机待验**· **Q-P17d** 书签/收藏/标记（**存储**，03 §4.1 无专表） |
| 55 | Q-P51 意见反馈 UI 入口（设置页「关于·诊断」区整区未实现） | 功能接线 | **已完成 2026-12-09**（ui 新 `feedback_settings.rs`：adw EntryRow+ActionRow+suffix 按钮 + 空内容禁用 + 提交中禁用 + 1 单测；接线 run→launch→shell→preferences；app `feedback_context` 前置检查 + `runtime.spawn` 异步提交（**受理语义**，不冻结 UI）+ media+lobby 双门诚实回退；设置类上下文改参数位直接构造（R5 ≤300 PASS）；1171/0） |
| 56 | Q-P50「关于·诊断」六项（版本/渠道/检查更新/更新历史/日志导出/诊断报告） | 功能接线 | **㊵轮已拆分裁定**：**版本**=口径不一致（UI 侧 env! 是 hermitix-ui 版本）→ **已修正**（app 注入）；**渠道**=运行期无渠道名 → **Q-P50a 已落**（core `channel_label` + app cfg 判定 + 关于区一行 + 版本口径修正；1178/0）；**检查更新/更新历史**（㊿+1轮**订正登记**：上轮「需更新源→规格缺失」判断有误——原型 P22 已定：**core::updater 渠道常量，CHANNEL/FEED 编译期注入，ADR-008，非服务端端点**）：**Q-P50b-1 已落·零网络·零逃逸口** —— core 新 `updater.rs`（`Channel` 四档+`custom` 兜底 + `feed_url()`（`option_env!`）+ `EvVerdict`/`ev_verdict`（EV 词表映射：命中→允许，未命中/空证书/空词表→**降级自签**，B-14 终签降级态）+ `update_check_available_text`（无 FEED→**明确不可用**，禁编造 URL）+ 3 单测）+ **新建 `app/build.rs`**（**仅渠道常量注入**：CHANNEL 环境变量优先否则按 feature 组合，FEED 取构建机 `HERMITIX_FEED_URL`，**未设置则不注入**；仅 std 无第三方依赖）+ UI「关于」区加**更新源**行（状态文案走 core 判据）；1191/0；**注入双通道核验**（二进制含 `standard` 串；FEED 未注入 → 不可用，符合设计）；**真机待验**。**Q-P50b-2（登记待补）** 检查更新按钮（需 FEED 请求/响应形态 + 灰度/更新历史落库 `meta.db update_state`）+ 更新包下载/安装 + 更新历史区；**日志导出**（㊾轮再拆分）：**Q-P50c-1 已落·零新增逃逸口** —— core 新 `export.rs`（`export_stamp` epoch 戳 + `log_export_dir/path` + 1 单测）+ app 新 `log_export.rs`（`write_log_export` 写文件 + **显式错误** + `log_export_callback` 闭包工厂 + 1 单测，走 `core::tmp::unique`）+ UI `LogPanel`「导出日志」按钮（**未注入时禁用**）+ `LogExportFn` 类型别名 + 注入链 `run→launch→UiShell::build` 各 +1 → 导出到 `{profile}/logs/hermitix-{epoch}.log` 并**回显路径**（**不代开**）；1186/0；**真机待验**。**Q-P50c-2（待你裁决）** 是否代开导出的日志文件（**新增逃逸口** + 平台差异 → 倾向不代开）；**诊断报告**（㊿轮**订正登记**：上轮「字段清单缺失」**判断错误**——**05 §6.8 已给完整字段清单**）：**Q-P50d 已落·零新增逃逸口·纯文本** —— core 新 `diagnostic.rs`（`DiagnosticFacts` + `redact_text` 抹路径/URL query/token 值/手机号 + `diagnostic_summary` 按 §6.8 字段顺序 + **不可得字段显式「未采集（依赖 …）」** + 2 单测）+ app `settings::diagnostic_context` 工厂 + `log_export::diagnostic_export_callback`（写 `{profile}/logs/hermitix-diagnostic-{epoch}.txt` + 显式错误）+ UI 独立「诊断」组 + 「导出诊断报告」按钮（未注入则禁用）+ 参数链 4 处各 +1；1188/0；**真机待验**。**Q-P50d-2（待你裁决）** ZIP 打包（需**新增 zip 依赖** → 规则 3 三重门）+ 代开文件（新增逃逸口）→ 倾向 ZIP 待批、代开不做。**Q-P50d-3（登记待补）** 姓名模式脱敏（需词典来源）· DB 完整性（需 `cache::quick_check`）· 栈顶三帧/最近错误（需 panic hook + app.log） |
| 57 | Q-P17d 位置型书签（用户手动位置；纯本地） | 功能接线 | **㊲轮 db 层 + ㊳轮 UI 入口 + ㊴轮播放器内添加 → 已销项**（db：迁移 `0004_bookmarks.sql` + `db/bookmarks.rs` add/list/delete + 4 单测 + 版本断言 3 处同步；UI：core 判据 `bookmark.rs`（router re-export）+ 域 `detail::add/list/delete_bookmark_local`（纯本地不入 outbox）+ app `media/bookmarks.rs` + 详情页 Tab 条（书签可点 / 剧集版本章节置灰+tooltip）+ 书签列表 + 删除 + 播放器页「添加书签」（位置由 `PlaybackState` 给出，按钮可用性数据驱动）；1176/0；**真机待验**（本机无 mpv） |
| 58 | Q-P17d-2 收藏 / 标记 的存储位置 + 跨端同步语义（媒体级标记） | 产品裁决 | **待裁决**（原型 1318 行明写「收藏/标记…无服务端点…**本地存储形态待补**」→ 存储位置与同步语义**属产品决策，禁自定**；㉟轮「倾向服务端建表」的判断**㊲轮已订正**；参照：music 域「收藏为持久标记，随 music 库跨端同步」/ lobby 域 favorites 本地表+同步） |
| 60 | **Q-P53（一）UI 重设计·导航栏比例**（用户截图取证，manifest id `2026-07-11-ui-redesign-01`） | UI 重设计 | **㊿+9轮部分落**：侧栏实测 **~100px**（设计常量 240/176 **未生效** → 真问题）；**联网取证受阻**（免费桥超时/预算耗尽 → **换路径**：原型 + 主流壳层通行区间 **200–280px**，**明确登记非联网取证**）；**三处修复已落**（`SIDEBAR_MIN_WIDTH` 176→**208**；`body`/`log_paned` 双层 `set_shrink_start_child(false)`；`CONTENT_MIN_WIDTH` 480→**360**，因 Paned 优先满足 end child 最小宽 → 挤掉侧栏）→ **效果未达成**（截图仍 ~100px，**根因未定位**）→ **下轮实证定位 + 截图复验** |
| 61 | **Q-P53（二）UI 重设计·风格统一** | UI 重设计 | **待落**：① token 体系统一（导航栏/内容区/卡片共用表面色+圆角+间距）② 去重复（**登录/服务端地址三处**：header 登录钮 + 侧栏底部登录 + 状态栏「登录到 …」）③ 双层标题栏（宿主标题栏 + 客户端 headerbar）处置 ④ **折叠图标条**（窄窗收起 56–64px，GNOME/KDE 通行做法） |
| 72 | **Q-P53（十二）退出保存当前尺寸（清单⑭ 读写双侧闭环）** | 布局合理性 | **㊿+20轮落**：机制核准（本地 crate 源码）——`Window::default_width/height()` 取**默认**非当前 → **禁用于写回**；`gtk4 auto/widget.rs` **无** `width()/height()`/`connect_allocate`；**`gdk4::Surface::width()/height()` 有** → **当前实际尺寸**可取，且 **gtk4 re-export gdk** → **零新增依赖** ✅。装配：`PageContexts` 加 `on_save_window_size: SaveWindowSizeFn` + 壳层 `connect_close_request` 取 `window.surface()`（**Option：None → 跳过落盘，不猜尺寸**）→ 调回调（失败只记 Warn，不打断关闭）+ `ui/app.rs::launch` 与 `ui/lib.rs::run` 各 +1 参 + **`app/src/settings.rs` 新 `save_window_size_callback`**（落盘下沉 settings，main 只调一行，守 R5）。**端到端验证**：Win32 `MoveWindow` → **1320×860** → 关闭 → 配置落盘 **`width = 1320` / `height = 860`** ✅ → **清单⑭ 读写双侧闭环**（core 写 ㊿+16 + UI 读 ㊿+18 + UI 写 本节）。**R5 守门**：接线后 main.rs **307 行** → 闭包下沉 settings + 合并注释 → **299 行 PASS** |
| 73 | **方向调整：服务端网页版优先（用户指令）** | 路线 | **㊿+21轮（2026-12-12）**：客户端（GTK）开发**后置**；网页版以既有资产优先（`/console` 管理台 + `/` media 播放器页，均已在 dev01 运行）。**补齐**：控制台「视频」外链 → **内嵌视频库管理视图**（新建库 name+type / 库表含扫描 / 条目表库筛选+播放器链接；媒体端点裸结构解析）；`ConsoleResourcesTest` +2 断言 → **5/5**；部署 dev01（**插件目录名必须 = Plugin-Id**，按本地目录名 scp 造出重复 id → 启动崩 → 合并进 `web-console-plugin/` 修复）→ `/console` 实测含新视图 ✅；**鉴权与数据面打通**（curl=页面 JS 同端点）：注册 201 → 登录 200 → Bearer 调裸结构端点 → 建库 201 → 扫描 200 ✅；**订正**：此前注册 400 是 PowerShell 剥内层引号伪故障（文件载荷后 201） |
| 96 | **Carbon 空态两分落地（初始空 vs 过滤零结果）** | 网页版规范 | **㊿+37轮（2026-12-12）**：调研规范转修复——books/video 两筛选视图补零结果态（有检索值/选库且 0 条 → 「没有匹配的书籍，请调整检索词」/「没有匹配该库的条目，请调整筛选或先扫描」）；deckEmpty 文案补下一步。**测试**：+2 断言 → **5/5**；线上 `HAS_ZERO_STATES=True` ✅。**工程口径**：空态两分（有筛选=零结果态）；空态文案必须含下一步动作；规范驱动补缺（调研文档直接转验收项） |
| 95 | **规则32 调研补缺：界面交互-Web控制台研究文档入册** | 调研 | **㊿+38轮（2026-12-12）**：研究库查缺（6 份界面交互文档均面向客户端，缺 Web 控制台 SPA 专项）→ 免费搜索桥调研（规则29）→ 新增 [界面交互-Web控制台](../../模型助手/docs/行业实践/界面交互-Web控制台.md)（6.8KB 六节格式）。**核心输入**：NN/g 数据表四任务（Find/Compare/View-Edit/Actions）· Carbon 空态两分（初始空 vs 过滤零结果）+ 主 CTA 空满态同位置 · 默认排序（无业务理由=最新优先）· 行操作 <3 行内/≥3 收菜单 · Cloudscape 三态分立。**对照自审**：15 条落地清单中 12 条已符合（分页/默认排序/403 友好/深链/toast…），**3 项 T4 待补**：过滤零结果文案、加载失败重试按钮、SPA 键盘可及性。**7 条反面模式中 3 条本轮前已抓已修**（硬编码 size/切筛选假空/裸 JSON 直出）。check_docs PASS 473 |
| 94 | **网页版全链路终验 13/13 PASS（零回归确认）** | 验收 | **㊿+37轮（2026-12-12）**：登录 + 11 数据端点 + 审计（预期 403）+ 2 静态页逐一实测——STEP1 登录/健康/库/条目（titleRaw 修复生效）/档位/任务列表（listByUser 生效）/历史/音乐/书籍/文档（上传文档在列）/学习/审计 FORBIDDEN（管理端语义+UI 友好）/分类/静态页 200。**零回归**。**工程口径**：终验跑全量非抽样；预期失败也要验（403 正确性）；字段修复用真实数据生效佐证 |
| 93 | **null 防御模式全量化（books 同标准 + 上传兜底）** | 网页版 | **㊿+36轮（2026-12-12）**：正则扫全部无兜底方法链（toUpperCase/join/substring/replace）→ 仅剩 2 处：books `b.format.toUpperCase()`（同 docs 缺陷模式）与上传 `f.name.replace`。**修复**：books `(b.format||"-").toUpperCase()`+title/id 兜底；上传 `(f.name||"unnamed.mp4")`。**测试**：+1 断言 → **5/5**；线上 `BOOKS_NULL_DEFENSE/UPLOAD_FALLBACK=True` ✅。**GitHub 补推完成**（attempt 2）双端一致。**工程口径**：缺陷模式命中一处就全量化排查；渲染防崩三件套；models 不保证非空 |
| 92 | **字段自审计：推断错误被实数据纠偏即时回滚 + null 防御落地** | 网页版 | **㊿+35轮（2026-12-12）**：系统化核对 console 全字段 vs 服务端模型（music/books/vision/audit record 组件全对）。**推断错误**：从源码构造推断 docs/audit 列表裸结构 → 改解析 → **真实 curl 上传验证推翻**（`response().json` 自动包 envelope vs `MediaReply.json` 裸出，两种 helper）→ 原代码对的、**即时回滚**。**真实数据收获**：响应实证 `"tags":null` → 保留 `(d.format||"-").toUpperCase()` + title 兜底 null 防御。**验证**：web-console **5/5**（+3 断言）；线上 `ROLLED_BACK/NULL_DEFENSE=True` ✅。**重要教训**：响应形状禁从源码推断、**只有真实 HTTP 响应是 ground truth**；同一 json() 在不同 helper 下行为不同；推断必验证、错了立即回滚 |
| 91 | **网页版方向阶段收口（阶段总结五节齐全登记）** | 治理 | **㊿+34轮（2026-12-12）**：阶段总结 [阶段总结-2026-12-12-网页版批](docs/交付成果/阶段总结-2026-12-12-网页版批.md) 五节齐全（做了什么/踩过的坑/可复用做法/环境与工具事实/待确认项+下一步第一动作）——覆盖第 81~101 轮网页版全弧（视频域全闭环/双页会话/令牌/视觉统一/部署治理/9 条坑/5 项可复用做法/2 项 V4 待决）；check_docs **PASS 473 篇** |
| 90 | **控制台 JS 对服务端模型自审计（字段名两处猜错即修）** | 网页版缺陷 | **㊿+34轮（2026-12-12）**：等浏览器验收期间自查——条目表 `m.title`/`m.type` 与 **MediaItem 模型不符**（模型是 **titleRaw** 且无 type；上传响应 JSON 实证）→ 标题恒 "(untitled)"、类型恒 "-"。**修复**：`m.titleRaw || m.objectKey || m.id`；类型从 objectKey 扩展名派生（MP4/MKV/WEBM）。**测试**：+1 断言（m.titleRaw，禁猜字段名）→ **5/5**。**部署+线上实测**：`HAS_TITLERAW/HAS_OLD_TITLE_GONE=True` ✅。**工程口径**：前端渲染字段必须对照服务端模型（Jackson 同名序列化）；无 type 从 objectKey 派生不造字段；自审计 = 等验收期间的高价值自查 |
| 89 | **ffmpeg 环境缺口诊断完备（修复提案共识就绪待拍板）** | 部署环境 | **㊿+33轮（2026-12-12）**：四事实全只读诊断——①宿主机无 ffmpeg ②容器有 apk 3.0.9 ③容器可达 alpine CDN（apk update 成功 28685 包）④`transcode.ffmpeg` 路径可配置（默认走 PATH）。**修复提案**：路径 A（推荐）容器 `apk add --no-cache ffmpeg` + compose 前缀兜底重建；路径 B 静态二进制+配置指向（离线兜底）。**门**：部署环境装卸 = 规则 3 三重门 → 诊断完备+回滚预案（apk del）+**待用户同意**。**工程口径**：先诊断后提案；路径可配置优先于硬装；consent-ready 提案等拍板不动手 |
| 88 | **转码任务列表端点（listByUser）+ 网页版任务表 + ffmpeg 环境缺口发现** | 服务端 + 网页版 | **㊿+33轮（2026-12-12）**：转码视图只能按 ID 手动查 → 服务端补 `GET /api/transcode?limit=50`（guard；裸数组）+ `TranscodeMapper.listByUser` + XML（最新优先）→ media **58/0**；网页版补「我的任务（近 20 条）」表（点行回填查询）。**端点验证**：list 200 + 真任务数据 ✅。**重要环境发现**：任务 errorMsg=`Cannot run program ffmpeg` → **dev01 容器无 ffmpeg** → 转码生命周期正常但执行必失败 → 修复需 Dockerfile/compose 装 ffmpeg（待确认 dev01 网络可达性；离线需二进制预置）→ **V4 待决**。**工程口径**：任务列表一等能力；环境缺口如实登记不把生命周期成功说成执行成功；部署资产改动需三重门 |
| 87 | **分页状态重置（切库/扫描/建库/上传后回第 1 页）** | 网页版 UX | **㊿+35轮（2026-12-12）**：闭环上轮登记——切库筛选不回第 1 页 → 从「全部库」第 5 页切到只有 1 页的库 → **看到空列表（假空）**。**实现**：四个入口全量重置 `videoPage = 1`（切库 onchange / 扫描完成 / 建库完成 / 上传完成——新条目按 listRecent 最新优先落第 1 页）。**测试**：+1 断言（重置存在）→ **5/5**。**部署+线上实测**：`HAS_PAGE_RESET=True` ✅。**工程口径**：分页与筛选联动必须重置页码（否则切筛选看到假空）；新增条目落列表头部时也要重置；状态重置的触发面要全量排查（四处） |
| 86 | **视频条目分页（库大时不丢条目）** | 网页版 UX | **㊿+34轮（2026-12-12）**：条目表硬编码 size=100 无翻页 → 库超 100 条**静默丢条目**。**实现**：`videoPage` + `VIDEO_PAGE_SIZE=20`（服务端 page/size/total 契约已有）→ 分页栏（上一页/下一页 + 第 X/Y 页·共 N 条）+ 边界禁用。**登记**：切库重置页码下轮细化。**验证**：web-console **5/5**（+1 断言）；线上 `HAS_PAGINATION=True` ✅。**工程口径**：服务端支持分页就别硬编码 size（丢条目是静默数据缺陷）；分页边界禁用而非隐藏 |
| 85 | **网页版全链路验收 + 审计 403 友好处理 + 管理员引导位发现** | 网页版验收 | **㊿+33轮（2026-12-12）**：curl 串完整用户旅程 9 步（登录/console/player/libraries/media/profiles/history/categories/**audit 403**）→ **审计 403 = 设计即管理端**（audit:read，正确行为）→ 控制台 403 时显示裸 JSON → 补**友好提示**（表格内提示需管理员权限）。**管理员引导位发现**：users 表 userId=1 = 首引导 admin（凭据不明，早于本会话）；后注册账号均 user 角色 → **dev01 无可用 admin** → 审计视图对测试账号恒 403（UI 已友好处理）。**需用户决策**：提供 userId=1 凭据 / 授权重置 users 表（不可逆，规则 3）/ 接受 user 角色验收。**验证**：web-console **5/5**；线上 `HAS_403_HANDLER=True` ✅ |
| 84 | **转码进度自动轮询（终态自停 + 离开视图自停）** | 网页版 UX | **㊿+32轮（2026-12-12）**：转码视图需手动点查询 → 补 `pollTranscodeTask(id)`（3s 间隔）。**终态集合源码核准（禁猜生效）**：TranscodeTask 常量 = pending/running/**done**（**非 completed**）/failed/cancelled → 非终态才续轮询；**双停**：终态自停 + toast，离开视图自停（禁后台空转）。**踩坑**：Java char 字面量 `'"done"'` 多字符非法 → 转义字符串。**验证**：web-console **5/5**；线上 `HAS_POLL/HAS_TERMINAL_SET=True` ✅。**工程口径**：终态集合从源码常量取；轮询必须双停；Java 单引号是 char |
| 83 | **播放器页 token 自动刷新（与控制台同享续期）** | 网页版 UX | **㊿+31轮（2026-12-12）**：闭环上轮遗留——播放器 `api(...)` 包装器 401 直接 throw。**实现**：`api(..., _retried)` 401 → `tryRefreshToken()`（读控制台写入的 **hermitix_refresh**，同源共享 → 播放器零登录即可续期）→ `applyToken(access, true)`（双键落盘）→ 重试一次；**refresh 轮换单独落 hermitix_refresh**（applyToken 只写 access）；失败按原 401 抛出不掩盖。**测试**：WebResourcesTest 断言 tryRefreshToken + /api/auth/refresh → media **58/0**。**部署+线上实测**：`PLAYER_HAS_REFRESH/GUARD=True` ✅。**工程口径**：共享会话的续期也共享（refresh 存一处两页同用）；轮换值单独落盘；_retried 防循环两页一致 |
| 82 | **token 自动刷新（30 分钟过期不再打断会话）** | 网页版 UX | **㊿+30轮（2026-12-12）**：access token 30 分钟过期且控制台不存 refresh、无刷新逻辑 → 过期后全 401 只能重登。**契约**（源码核准）：`POST /api/auth/refresh {refresh}` → 同形 tokenPayload，**refresh 轮换**。**实现**：login 存 `hermitix_refresh`；`api()` 401 → `tryRefresh()` 换新 token（**双键同写**）→ 重试一次（`_retried` 防循环）；失败透传；logout 三键同清。**测试**：+2 断言 → **5/5**。**e2e**（curl）：登录 200（refresh 36 字符）→ refresh **200**（新 access + 轮换 refresh）✅；部署 READY ~8s → 线上 `CONSOLE_HAS_REFRESH_LOGIC/RETRY_GUARD=True` ✅。**遗留**：播放器页刷新逻辑登记下轮（api 包装形状不同）。**踩坑**：部署 workdir 错到仓库根 → scp 相对路径失效 → 修正 |
| 81 | **播放器深链（控制台条目一键直达定位）** | 网页版 UX | **㊿+29轮（2026-12-12）**：控制台条目「播放」仅跳播放器首页 → 用户须再找一遍。**实现**：播放器 `loadItems()` 后读 `?item=<id>` → 命中则**选中+滚动定位**（**不自动起播**，副作用交用户）；未命中如实提示（不在前 50 条/被筛选）；控制台条目行「播放」→ `/?item=<id>`。**测试**：WebResourcesTest 断言 URLSearchParams → media **58/0**。**部署+线上实测**：`PLAYER_HAS_DEEPLINK=True` / `CONSOLE_DEEPLINK_LINKS=True` ✅。**工程口径**：深链语义=定位不=自动播放；未命中如实提示；自家两页间深链是自家契约可直接实现 |
| 80 | **网页版转码管理 + 播放历史视图（能力面全量暴露）** | 网页版功能 | **㊿+28轮（2026-12-12）**：控制台补齐既有服务端能力最后两块（零服务端改动）。**转码管理**：提交（条目+档位下拉，profile 可缺省 universal-mp4）/按 ID 查询（status/progress/output_key/error_msg）/取消（DELETE 幂等）；**诚实边界**：服务端无「列我的任务」端点 → 按 ID 查询（提交后回填 ID），不假造列表。**播放历史**：裸数组 PlaybackRecord（itemId/position/duration/lastPlayedAt）近 50 条。**验证**：web-console **5/5**（+2 断言）；部署 READY ~8s；线上四判据全 True ✅。**工程口径**：能力面全量暴露前先核端点契约；无列表端点就按 ID 查询（禁假造）；裸结构与包装结构逐端点解析 |
| 79 | **播放器页设计令牌对齐项目色板** | 网页版视觉 | **㊿+27轮（2026-12-12）**：播放器页（`/`）自造令牌（`--bg:#14161a` 中性深灰 / `--accent:#4f8cff`）与项目色板不一致 → 两页视觉割裂。**最小对齐**：变量名保持本页原名，仅 6 个令牌值对齐（bg `#0b1220` / surface `#131d33` / border `#1e293b` / ink2 `#e2e8f0` / ink3 `#c3cedd` / primary `#0ea5e9`）+ 字体栈补 Microsoft YaHei。**验证**：media **58/0**；线上 `TOKENS_ALIGNED=True` + `OLD_TOKENS_GONE=True` + `FONT_ALIGNED=True` ✅。**工程口径**：多页视觉统一先统一令牌值（变量名可保留收敛改动面）；令牌注释标来源 |
| 78 | **双页共享会话（控制台 ↔ 播放器 token 键统一）** | 网页版 UX | **㊿+26轮（2026-12-12）**：控制台（`hermitix_token`）与播放器页（`hermitix.token`）**同源不同键** → 用户须登录两次。**修复（双页对等读写两键）**：播放器读加 `hermitix_token` 回退 + remember 写两键；控制台读加 `hermitix.token` 回退 + login 写两键 + **logout 双键同清**。**测试**：ConsoleResourcesTest 断言两键并存 → **5/5**；media **58/0**。**部署+线上实测**：`PLAYER_READS_BOTH=True` / `CONSOLE_WRITES_BOTH=True` ✅。**工程口径**：同源多页应用的会话键是跨页契约（新增页面先对齐键名）；读写两侧都要双键（单侧修=半修）；logout 必须同清全部会话键 |
| 77 | **库归属分配能力（服务端补端点 + 网页版闭环）** | 服务端 + 网页版 | **㊿+25轮（2026-12-12）**：补上轮诚实标注的服务端缺口（upload 无 library_id 且无分配端点 → 上传条目永远归不了库）。**新增**：`POST /api/media/{id}/assign`（guard；library_id 必填；条目 404 / 库 404 分项校验）+ `MediaItemMapper.updateLibrary` + XML（libraryId 允许 null = 移出库，端点按需收紧）+ `MediaItemMapperTest.updateLibraryMovesItemBetweenLibraries`（H2 归属更新 + 新旧库列表对账）→ media **58/0**。**网页版**：条目行内「移入库」下拉（排除当前库）+ assign 调用 + 失败 toast + `videoLibCache`。**端到端**（curl=页面同端点）：assign 200 → libraryId=电影库 → 库筛选列表 total=1 ✅。**部署**：media + web-console 两插件 classes 合并进 dev01 Plugin-Id 目录 → READY ~8s ✅。**工程口径**：错误的设计直接重构（补端点而非绕）· 404 语义分项 · mapper 层语义完整（null=移出库） |
| 76 | **网页版视频上传入口（端到端打通）** | 网页版功能 | **㊿+24轮（2026-12-12）**：控制台视频视图补**上传卡片**（标题可选 + 多选文件；诚实标注「上传后先归全部库，库归属分配为服务端待补能力」——upload 端点无 library_id 是现状）。**契约**（源码核准）：`POST /api/media/upload`（object_key=media/<名>、content_type、title 三 query）raw octet-stream ≤2GB 重复 409。**JS 范式**：原始 fetch + Bearer（api() 助手强制 JSON 头不适用；首版漏 Authorization + 残留垃圾键当轮自测修正）。**e2e**（curl=页面同端点，ffmpeg 生成 10890B 真实 mp4）：登录 200 → 上传 **201**（fileSize=10890、title=测试样本）→ `GET /api/media?size=5` 列表可见 ✅ |
| 75 | **浏览器走查：发现并修复 VIEWS 路由表缺 video** | 网页版缺陷 | **㊿+22轮（2026-12-12）**：浏览器通道打开 `/console` 走查 → **发现真缺陷**：`VIEWS` 路由表缺 `"video"` → 登录后点「视频」**内容区白屏**（上轮引入视图漏改路由表）→ **修复**：VIEWS 补 `"video"` + 测试断言路由表含 video（防回退）→ **5/5** → 部署 dev01（正确目录）→ 线上 `VIEWS_HAS_VIDEO=True` ✅。**诊断方法论**：截图近空≠页面坏（深色主题小表单压缩即几 KB；后台标签 Chrome 节流）→ **客观判据链**：线上 HTML 结构平衡（section 10/10）→ `node --check` 内联脚本无语法错 → 读源码发现 VIEWS 漏项。**受阻记录**：桌面输入通道（click 触发文件选择器守卫 / type_text 落宿主窗口 HOST_INPUT_DENIED）→ 坐标点击对 SPA 不可靠，改走代码级判据+线上 HTML 实测。**工程口径**：**新增视图必须同步路由表**（视图清单与 VIEWS 是两个事实，改一漏一即白屏）· **测试断言盯成对事实** · **无图像输入模型用 DOM/文本判据替代截图** |
| 74 | **测试账号环境化（用户指定）** | 测试数据 | **测试账号 aspinacher/password**（用户指定，**禁硬编码**）：经 API 写入 dev01 运行数据（userId=3，201）+ 登录验证 200 ✅；`git grep` 实证**凭据零入源码**（命中仅为仓库地址/本机用户名非凭据提及）；载荷文件 `.tmp/` 即用即删；**纪律**：测试凭据只存运行数据/部署环境，源码与提交零凭据 |
| 71 | **Q-P53（十一）风格统一落地二（澄清 + 定界）** | UI 重设计 | **㊿+19轮（无代码改动，避免无谓改动）**：① **深灰非纯黑已满足并订正待落清单**（`DARK_PALETTE` bg `#0b1220`/pane `#0e1a33`/surface `#131d33`/hover `#1a2740`/border `#1e293b`，全仓零纯黑；调研原则 3 → **移除待落项**）② **双层标题栏真因确认 = CSD 在 Windows 不生效**（`shell.rs:600` `set_titlebar`；GTK4 CSD 仅 Linux/macOS → HeaderBar 落到系统标题栏下方 → **叠两层**）→ 修法 = **自绘标题栏**（`set_decorated(false)` + 三键 + 双击最大化 + 拖拽区 + resize 边框 + 焦点环）→ **成套补齐否则成残缺窗口**（原则 2）→ **单列一轮，不硬凑** ③ **GTK4 0.11 无当前尺寸 getter**（`auto/widget.rs` 无 `width()/height()`，gdk4 surface 亦无）→「退出保存当前尺寸」需换机制 → **核准后落** ④ **桌面核验恢复**（三国演义会话确认 pixel-verify 收口、wincu 空闲）→ **即刻派子智能体补做 GUI 核验**（侧栏 64px 首字图标栏 / 登录页 / 窗口尺寸 ~1490×920），纪律=标题精确匹配+进程名核对+20s 间隔重试≤5 次+失败报原文；⑤ **GitHub 补推**（链路持续不稳，gitee 已闭环，GitHub 落后 2 commit） |
| 70 | **Q-P53（十）窗口尺寸恢复侧闭环** | 布局合理性 | **㊿+18轮落**：上轮 core 侧持久化（㊿+16）→ 本轮 **UI 恢复侧**（config → 壳层默认尺寸）→ **清单⑭「窗口 bounds 持久化」闭环**。装配：`PageContexts` 加 `window_size: Option<(i32,i32)>`（**成束通道**，不加 build 参数）+ `ui/app.rs::launch` 与 `ui/lib.rs::run` 各 +1 参 + `ui/shell.rs` 设 `default_width/height`（None → **1280×800**）+ **`app/src/settings.rs` 新 `window_size(store)` 取值**（只读取值，与 `server_context` 同处）+ `app/main.rs` 只调一行 → **main.rs 285 行 PASS**（R5 薄入口）。**端到端验证（客观等价证据，桌面截图受阻 → 改 Win32 实测）**：配置 `[shell] width=1500 height=950` → 启客户端 → **Win32 `GetWindowRect` 实测 = 1490×920**（差值=Windows 阴影边框）→ **恢复侧生效** ✅ **诚实边界**：GTK4 `default_width()` 取的是**默认**而非**当前** → **「退出保存当前尺寸」需先核准 getter** → **不硬凑**，登记下一轮 |
| 69 | **Q-P53（九）风格统一落地一** | UI 重设计 | **㊿+17轮落**（用户「界面风格不统一」诉求的具体面）：**同一事实两处呈现** —— header 会话标签「`{url} · 未登录`」+ 状态栏「`Profile X · 服务端 {url}`」→ **地址只留 header 一处**，状态栏**只报 Profile 名**（两分支同文案 → 合并单一表达式）✅；**清除语义补齐**：新增 `parser::remove_section_keys`（**删键**，整行删除含该行注释；缺键/整节缺失 → 不动文件）+ `save_window_size(None)` 改用它 → **上轮「假清除」闭环** ✅（单测：尺寸键已删 + 同段其他键保留 + 内存清空）；**有意保留**：header 登录钮 + 侧栏底部登录 = **同动作双入口**（视觉权重已分层，调研原则 4「常驻不隐藏」）→ **非重复事实，不删**；**跨工作区范式互鉴**：hermitix-twin `9937bcf`「弹窗单例句柄」→ **核我方实现确认阅读器独立窗已是单例**（启动期建一次 + `present()` 复用）→ **不照搬**并**跨会话订正**先前判断；**架构约束**：壳层不持 ConfigStore（「UI 零持有配置存储」）→ **UI 应用尺寸**需扩 `PageContexts` → **下一轮**；**踩坑**：rustdoc 新段落需空行分隔列表（否则「doc list item without indentation」） |
| 68 | **Q-P53（八）窗口尺寸持久化** | 布局合理性 | **㊿+16轮落 core 侧**（调研库清单⑭「窗口 bounds 持久化 + 恢复时校验屏幕范围」）：**只持久化尺寸**（位置需 gdk4 屏幕范围校验，多屏/拔屏后可能越界 → **下轮可选**）；core 新 `WindowSize{width,height}` + **纯函数** `normalized`（合法 **900×600 ~ 3840×2160**，越界 → `None`，**禁**越界尺寸落盘/应用）+ `Config.window_size` + `save_window_size`（复用 `update_section`）+ `[shell] width/height` 解析（**两键同时合法**才生效）+ **2 单测**（归一化正反例 + 解析/写回往返/同段其他键保留）；**1203/0**（+2）✅ **两个诚实边界**：`update_section` **不删键** → **清除语义**（删键）需专门函数 → 本轮 None = **不落盘 + 内存清空**并登记下轮（**不做假删除**）；**UI 应用尺寸**（启动恢复 + 退出保存）**下轮** |
| 67 | **Q-P53（七）侧栏折叠为图标栏** | 布局合理性 | **㊿+15轮落**（调研库清单⑧）：现有 `☰` 折叠是「**完全隐藏**侧栏」→ 与清单⑧「折叠为**图标栏**」不符（隐藏丢导航位置感）→ 改为 **64px 图标栏**（CSS 早已预留折叠 64）+ **零依赖字形**（项目**零图标资产** → 新纯函数 `pages::nav_item_glyph`：中文**首字**/ASCII 首字母大写/空→`?`，**禁空字形**；折叠态 label=字形 + **tooltip 全名**，展开态复原）+ `nav_label_for(id)`（未命中回退 id，**禁空文案**）+ **2 单测**；实现：`theme.rs` 新增 `SIDEBAR_COLLAPSED_WIDTH=64`；`build_headerbar` 增 `nav_buttons` 参数；toggle = **Paned position 240↔64 + `rail.set_width_request` 同步 + 条目文案切换 + 日志**；调用点传 `shell.nav_buttons.clone()`；**1201/0**（+2）✅ 客户端 release 单实例（PID 44476）✅ **诚实边界**：**GTK4 0.11 无窗口尺寸变化信号**（本地 crate 源码检索：无 `connect_size_allocate`）→「<960px **自动**折叠」需**轮询**替代 → **登记下轮，不硬凑**；折叠后主内容横向 **≥93%**（≥60% 红线） |
| 66 | **Q-P53（六）客户端布局与控件比例红线** | UI 重设计 | **㊿+14轮落**（依据：跨会话调研库《界面交互-客户端布局》14 条清单 + 66 处内联来源，**规则 32 先查库**）：**逐条自查 → 修正 → 红线固化为门禁单测**。**修前违规**：顶栏 **64px**（`HEADER_HEIGHT` **只定义未在 CSS 生效** → `.hermitix-header{min-height:0}`）· 工具栏总高 **136px**（600 高时 **22.7% > 1/5**）· **9 处间距非 4 倍数** · 图标命中区 **16px < 24**（WCAG 2.5.8 AA）。**修正**（`ui/theme.rs`，零新增依赖、不改交互逻辑）：顶栏 64→**48** 且 `.hermitix-header{min-height:48px}` → 工具栏总高 **120px = 600/5 恰好达标**；**9 处间距 → 4 倍数**（**边框 1px 属描边豁免**）；图标命中区 **≥24×24**。**门禁**：新增 `theme::tests::layout_red_lines_hold`（间距 4 倍数扫描 + 顶栏区间 + 工具栏总高 ×5 ≤600 + 24×24 命中区）→ UI **174/0**（+1）✅。**已 PASS 项**：主内容横向 **73% ≥60%** · 最小窗 **900×600**（比建议 720×480 更严）· 单实例锁（双窗口根治）**待落项**：**<960px 侧栏折叠图标栏**（CSS 已预留折叠 64 宽）· **窗口 bounds 持久化 + 恢复校验屏幕范围** · 风格统一（深灰非纯黑 / 登录与地址三处去重 / 双层标题栏） |
| 65 | **Q-P53（五）登录页打不开 + 双窗口根治** | UI 缺陷修复 | **㊿+13轮落**：① **登录页打不开根因 = 导航判据缺「系统页」类**（`resolve_nav_target` 只认域路由/域页 id → `login`/`settings` 落 `NavTarget::Unknown` → navigate 只记 Warn「导航目标未知名（login）：已忽略」→ **不切页**；**禁**把系统页塞进域页集合）→ 新增 **`NavTarget::System`** + navigate 分支（切栈页 + 日志 + 状态 + **不落盘**）+ **1 单测**；**验证走仓库既有 smoke**（`smoke_hook`：`activate_action("login")` → 断言栈可见 child = `LOGIN_ID`）→ `HERMITIX_UI_SMOKE=verify` **EXIT=0** ✅（修复前必红）② **双窗口根治**（新 `app/src/single_instance.rs`：`File::try_lock` 锁 `<profile_dir>/app.lock`，**零新增依赖**；已在运行 → 提示 + `process::exit(0)` **不新开窗口**；IO 失败不阻断；**headless 豁免**；**R8 合规**）+ **2 单测**；**实测实例 2 提示后退出 → `PROC_COUNT=1`** ✅ ③ **R5 守门**（接线后 318 行 → 下沉 guard + 合并注释 → 300 行 PASS）；**R8 自查**（单测 `env::temp_dir()` → 改 `hermitix_core::tmp::unique`）④ **规则 32 查库**（`模型助手\docs\行业实践\`）：清单 15「一层反馈原则」↔「点了没反应」；反面模式 9「窗口泛滥」↔双窗口 → 风格统一落点清单已定（**下轮**） |
| 64 | **Q-P53（四）日志覆盖面** | UI 缺陷修复 | **㊿+11轮落**：用户实测「日志窗口不显示日志」→ **根因 = 两套日志体系分离 + 覆盖面**（net 层走 `tracing` **不进 UI 面板**；壳层面板只收**壳层动作**日志 → **媒体域事件全部缺席**）；**复用已有事件**（`MediaEvent::Failed{request,message}` / `PlaybackControl{label,message}`，**禁新增事件类型**）+ **新 `ui/media/log_line.rs`**（`media_event_log_line` 纯函数 + 2 单测：失败成 Warn 行 / **高频 `PlaybackState` 不记**）+ **`ui/shell.rs` 壳层另订阅一份 media 事件**（`events_receiver.clone()`，async_channel 的 Receiver clone 后**各收一份** → **广播语义**）→ 命中即 `shell.log.append`；**app 侧零改动、MediaPageContext 零改动**；记 Failed/PlaybackControl/Loaded/DetailLoaded/BookmarksLoaded/VersionsLoaded/ChaptersLoaded/TranscodeTasks/DownloadRows；1195/0（+2）✅ 客户端 release 单实例（PID 14696）✅ |
| 63 | **Q-P53（三）dev01 真机部署 + 合规撤回** | 部署治理 | **㊿+10轮完成**：① **合规撤回**（跨会话检查指出「本机装 Docker Desktop」**违反规则 11**（服务端测试一律 dev01，不在本机 Docker 凑合）→ **具体禁令优先于规则 3 的一般同意**（用户「部署下」= 部署服务端，≠ 同意本机装 Docker）→ 本机 Docker **已完全移除**（用户指令执行）→ **回 dev01 路线**）；② **dev01 零拉取跑最新 jar**（新增入库脚本 `scripts/deploy-dev01-jar.sh`：容器 `hermitix-htpc-latest`、宿主 **18082**、网络 `hermitix-run_default`、镜像本地已有、CMD 含 **`-Dhermitix.config=/app/application.yml`**（**缺它 → config-plugin 空配置 → auth 不注册路由 404**，对照既有工作容器定位）、env 覆盖 JDBC/S3/redis、`application.yml` **复制进 dist**（只读挂载不能再建挂载点）、健康轮询）→ **服务端已在跑**（`/health` 200；插件 16 个装配；auth 路由已注册 400）；③ **登录未达成**（curl → 400「请求体 JSON 格式错误」，curl JSON 有效 → **疑为 curl 与 Rust net 层差异** → **待客户端实测**）；④ 「日志不显示」根因=**覆盖面**（只有壳层动作日志）；⑤ 「侧栏宽度」三处修复已落但**效果未验证**（根因未定位）；⑥ 「多了一个窗口」已清理（单实例） |
| 62 | **Q-P1（真机·部分解锁）** | 真机验收 | **客户端已可启动**（**启动崩溃已修**：`availability.rs` 用 `Handle::current()` → GTK 主线程**无 Tokio runtime** → panic「there is no reactor running」/退出码 `0xC0000409` → 改**同步探测** → 现进程存活，用户可见界面）；**mpv 已装**（winget `mpv-player.mpv-CI.MSVC` 0.42.0；回滚 = winget uninstall）；**Docker Desktop 已装**（4.102.0，引擎待启）；**dev01 服务端实例未起**（镜像白名单仅 mysql/redis/temurin，**无 S3 实现镜像可拉** → rustfs/minio/mc/localstack/garage/seaweedfs 全 FAIL）→ 登录/媒体库数据面**待验** |
| 59 | Q-P17b-meta `media_item` 元数据六列恒 NULL（duration/width/height/codec_video/codec_audio/bitrate） | 功能缺口 | **㊸轮新登记**：服务端扫描（`MediaScanService`，S3-only）**只写** `file_size`/`title_raw` 等 → 六列**恒 NULL**（setter 仅 model 定义处，**无调用点**）；影响：① Q-P17b 版本列表副行实际**只有「体积」**（core 判据按可得项拼接 → 诚实降级，无假信息）② 媒体库卡片/详情的画质与时长**服务端侧无源**；补齐选项：① 服务端媒体探测（同 Q-P17c 路径 A，需外部依赖）② 客户端播放时上报 mpv 观察值（**新能力**；duration 有项目内证据，width/height/codec 的 property 名待权威核实）③ 保持现状（副行只有体积，诚实）→ **倾向 ③**；**本轮已做**：服务端版本列表端点契约诚实化（javadoc 显式声明恒 null） |
| 30 | Q-P21 键位缺口能力补齐（域层 set_volume + mpv fullscreen 命令） | 功能接线 | 待做 |
| 28 | Q-P21 键位缺口能力补齐（域层 set_volume + mpv fullscreen 命令） | 功能接线 | 待做 |
| 24 | 域内返回语义裁决（Q-P18：落回默认页 vs 真栈 push/pop） | 决策 | 待裁决（方案 §1.3 未定义；本步按单页栈等价实现） |
| 23 | 播放器页 UI（media.player 页，数据面⑧步已备） | 功能接线 | 待做 |
| 24 | P7 详情页元数据部分（media.detail） | 功能接线 | 待做；四 Tab 端点缺口转服务端 **Q-P17** |
| 22 | mpv property 读取通道（缓冲段 / 章节标记，Q-P16） | 功能接线 | 待做（域层现无 property 读取；禁用假进度条） |

## 已完成基线（2026-12-07 核）

- M7-h 标签管理面（UI+桥+4 单测+真机正反）：149 测试全过、clippy 0、fmt 0。
- 批量失败明细 UI、音乐迷你条壳层批：均全绿。
- 真机冒烟：门 1+media 14/0+music 9/0+vision 9/0+learn 8/0+docs 10/0；book 读口 2/0（写口 SKIP=空库）。
- dev01：四容器在线（重启自愈后 16 插件全 STARTED）；Maven 构建已根治（cache relativePath）。

## 脚本资产审计（2026-12-07，纪律 1 落地）

- .task-memory/sec-reg/：11 个常驻回归资产（7 冒烟+门 1+契约 diff+基线+tag-verify），README 统一登记口径——合规。
- hermitix-htpc-server/scripts/：仓库正式脚本（build/contract-check/gate3/sync-gitee/media-smoke/verify-lobby-gate）——合规。
- .tmp/proto_serve.ps1 + proto_serve.log：**运行中本地预览服务（8791）的守护脚本与日志**，非一次性临时脚本；
  定位=守护运行中进程（意外退出 2s 重拉），随服务共存，不清理；若预览服务停用则随之删除。
- 结论：无散落一次性脚本；后续验证一律进 sec-reg（受治理）或仓库 scripts/。

## 本轮进展（2026-12-07 goal round 1）

- 事项 1（book 写口真机往返）**完成**：sec-reg/book-smoke.ps1 升级 PASS=7 FAIL=0
  （进度 PUT→GET 往返+不存在 404；幂等复用 __smoke_ 书禁累积）。book 从「读口 2/0+SKIP」升为写读双通。
- Q 项更新：Q1 扩容为「服务端校验缺口二连」——标签名不拒逗号分隔符（200）、进度不校 percent 越界（200）；
  客户端 guard/clamp 是唯一闸门（均有单测覆盖），待用户终裁服务端是否同拒。
- 资产纪律新增：PowerShell 脚本含中文必须 utf8-BOM 落盘（无 BOM 时 -File 按 ANSI 解析致引号被吞）。

## 本轮进展（2026-12-07 goal round 2）

- 工作区三门禁核验：fmt/clippy/test 1058 全过（健康基线固化）。
- learn 域写口补口完成：learn-smoke PASS=17 FAIL=0（卡片 CRUD+review 刻度正反）；
  learn 从「读口+卡组写口」扩为「卡组+卡片+刻度」三层写口全覆盖。
- 剩余项：Q1/Q3（服务端校验缺口）与 Q2（404/403）待用户终裁；office 冒烟仍阻塞；
  客户端持续打磨滚动。music/media/vision/docs/book/learn 七域冒烟在册。

## 代码质量判定（2026-12-08：pedantic 扫描后判定无需打磨动作）

- hermitix-ui clippy 默认级 **0 warning**（-D warnings 门禁全绿）；
- pedantic 级 880 条（文档反引号/must_use 属性/cast/wildcard import），均为可选严格集，
  运行时无影响；wildcard 28 条=模块拆分配套（allow(unused) 有意为之）——**判定不镀金，不动作**；
- 后续若团队标准升级到 pedantic 再统一处理（避免零散打磨）。

## 全 workspace rs 超限清单（2026-12-08 全量复扫发现，规则 22 治理范围补充）

> 此前规则 22 治理只覆盖 hermitix-ui；本轮全量复扫发现其他 crate 共 24 个超限（+smoke_hook=25）。
> 按优先级滚动拆分（先大后小，同 hermitix-ui 范式：括号深度定位+原子脚本+跨模块可见性）。

| crate | 文件 | 行数 |
|---|---|---|
| lobby | sync/mod.rs | 2075 |
| core | config.rs | 1905 |
| media | sync/mod.rs | 1432 |
| net | download.rs | 1401 |
| vision | albums.rs | 1276 |
| book | reader.rs | 1289 |
| book | library.rs | 1116 |
| book | client/mod.rs | 1061 |
| learn | review.rs | 1220 |
| learn | db/deck.rs | 1038 |
| music | playlists.rs | 1011 |
| media | library.rs | 1014 |
| net | client.rs | 805 |
| music | library.rs | 954 |
| learn | mirror.rs | 926 |
| net | ws.rs | 879 |
| media | player.rs | 880 |
| ui | shell.rs | 868 |
| ui | app/smoke_hook.rs | 1181（评审稿已呈报） |
| learn | cards.rs | 844 |
| learn | tests/learn_db_smoke.rs | 818（测试文件酌情豁免） |

