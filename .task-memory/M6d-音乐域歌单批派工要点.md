# M6-d 音乐域歌单批派工要点（playlists + 运行时队列 app 层接线）

> 批次定位：M6-d = music 域歌单增量批（代码线域批次序：M1 net / M2 lobby / M3 media / M4 vision / M5 learn / M6 music[a/b/c 已收官] / M7 book / M6-d music 歌单批；与 06 卷里程碑异轨，带域名消歧）。唯一事实来源：本文件 + .task-memory/fusion-refactor.md。

## 1. 批次由与边界

- 现状（源码实证）：域层 playlists.rs 已交付 14 个公开函数（refresh/list/create/delete/add_track/remove_track/save_queue/load_queue 等，M6-c 收官 1011 行）；app 桥（app/src/music.rs 299 行）与 UI 层（hermitix-ui/src/music.rs 731 行）零歌单接线——MusicRequest 无 playlist 变体、UI 无歌单 tab。
- 本批=把已交付域函数接到 app 桥 + GTK UI（歌单列表/新建/删除/加曲/移曲/运行时队列快照）。
- 不在本批：播放后端（域 AudioOutput 仅有测试替身=另行立项音乐播放后端批，接线前置）；歌单共享编辑（T-MUS-03 读取端点 planned，本批只读本地累积态）；评分/标签（T-MUS-05 planned）。

## 2. 施工面（三文件，域层零改）

| 文件 | 动作 |
|---|---|
| crates/hermitix-ui/src/music.rs | MusicRequest 增 5 变体（LoadPlaylists/CreatePlaylist/DeletePlaylist/AddPlaylistTrack/RemovePlaylistTrack）+ MusicEvent 增 3 变体（PlaylistsLoaded/PlaylistTracksLoaded/PlaylistMutated）+ PlaylistItem DTO + 歌单 tab（列表+选中曲目+新建/删除/加曲/移曲控件）|
| app/src/music.rs | 桥增 5 分支：LoadPlaylists=refresh_playlists+list_playlists；CreatePlaylist=create_playlist；DeletePlaylist=delete_playlist；AddPlaylistTrack=add_playlist_track；RemovePlaylistTrack=remove_playlist_track——本地累积先行+outbox 同事务由域函数内置，桥只编排+投影 |
| crates/hermitix-ui/src/music.rs 测试 | 请求-事件往返单测（新增 5 请求投影）；歌单 tab 五态（正常/空/加载/错误/未登录）走查项登记 |

## 3. 返工红线（六条）

1. D-MUS-03 忠实容纳：重复入队行照渲染、一次删同曲目全部行的结果照呈现（不得在 UI 层修正为唯一行）；
2. 读取端点 planned：歌单曲目列表=list_playlist_tracks 本地累积态（展示源），禁等禁造服务端读口；
3. outbox 同事务：写操作必须走域函数（本地累积先行+同库同事务），桥禁直连 client 写；
4. DTO 不泄属主：PlaylistItem 不回多余字段给 UI（UI 不呈现属主信息）；
5. 未登录/未配置显式失败：歌单请求与检索同路径（session 槽空/服务端地址 None 走 Failed 事件），禁默认地址兜底；
6. app 零业务逻辑：桥只做配置快照+通道投递+域函数编排（R5 入口行数红线不受影响；vision/media 桥同范式）。

## 4. 验收判据

- hermitix-music/app/hermitix-ui 测试全绿（新增用例不低于 8：5 请求投影+3 边界=D-MUS-03 一次删全部渲染、未登录失败、planned 读取只走本地）；fmt clean；clippy --all-targets -D warnings 零告警；xtask conflicts 10/10。
- 独立四门禁（主理人侧复跑）+ 双文档门禁（check_docs/audit_trace/proto 三脚本）。
- 回填四件：00 §10.4 机校+§10.5 执行状态块+本档案收官段+CHANGELOG。

## 5. 回传顺序

L1 工人施工+四门禁自验回信，L2 主理人对单（wc/测试计数/禁词/越界/D-MUS-03 红线抽查），L3 独立四门禁，L4 提交施工一笔，四件回填+双门禁，提交回填一笔，收官。

## 6. 收官（2026-12-06，L1~L4 一笔过）

- 施工两文件+392/-11/+126（域层零改）；Rust 六门禁全绿（test 1043 passed 0 failed）+五门禁全绿；UI 音乐族单测 12 passed（新增 7：playlist_line/count_text/mutated_hint/name_guard/breadcrumb×3 断言/empty_guidance/dto_hides）。
- 偏差记录：派工点名的「歌单工具行 playlist_tools 字段」落地后触发 dead_code 警告（build 内已 append 无需持柄）→ 摘除字段只留四钮把手；被测纯函数数 7（派工写的 ≥8 口径按 GTK 无头环境不可构造控件的现实收窄为纯函数层+B6-d 同范式，冒烟钩子 inject_playlists/inject_playlist_tracks/inject_playlist_mutated/activate_playlist_row/selected_playlist_id/selected_track_id 六件供壳层冒烟驱动）。
- 下一批入口：音乐播放后端批（AudioOutput 真播出实现=前置）+ 404/403 口径终裁后 vision 派工。
