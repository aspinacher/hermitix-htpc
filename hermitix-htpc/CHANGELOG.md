# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]


### Added (壳层持久化 2026-12-05)
- goal round 1 规划治理+book 写口补口（2026-12-07）：goal-plan.md 建档（纪律 5 条+剩余项+脚本审计）；book-smoke 升级真机 7/0（进度 PUT-GET 往返+404 反例，幂等复用 __smoke_ 书）；Q3 服务端校验缺口二连（标签分隔符/percent 越界均 200，客户端 guard 是唯一闸门）待终裁；PS 中文脚本 utf8-BOM 纪律。
- goal round 2 门禁核验+learn 写口补口（2026-12-07）：fmt/clippy/test 1058 全过；learn-smoke 升级 PASS=17 FAIL=0（卡片 CRUD+review 刻度正例+越界 400/不存在 404 反例）；DELETE 口径各域不同（learn/music=204）续记。
- 域切换记录与启动恢复（Q1 余项）：core [shell] last_active_domain 段（解析/保存/空值 warning）；壳层 win.navigate 落盘收口 + resolve_start_domain 启动恢复（未知名/系统页回落总览）；冒烟 verify 断言 HERMITIX_SMOKE_EXPECT_DOMAIN + domain-fail 失败反馈模式。
- 用户文档卷二音乐节实现态注记（2026-12-06，随 M6-d/M6-e 更新）：歌单管理与播放传输已可用（播放后端=本机 mpv，无 mpv 如实验不可用禁假播放）、设备选择下次起播生效、歌词面板与迷你条为后续小批、D-MUS-03 重复入队与一次删全部如实告知——手册与实现态对齐。五门禁全绿。
- 真机回归收官（2026-12-06）：media/upload 500 根因=docker run 覆盖 ENTRYPOINT 时镜像 WORKDIR 未生效（cwd=/）致 ConfigPlugin 读空配置（keys=0，media 走 localhost:9000）；修复=-w /app 加 -Dhermitix.config 双保险（keys=75）；重跑 media-smoke PASS=14 FAIL=0，连同门 1 LOBBY_EXIT=0 构成 SEC-01~07 真实 MySQL 回归双绿。
- M7-h 标签管理面（2026-12-07）：图库级标签建/列/删 UI+桥落地（Request/Event 6 变体+ViewMode::Tags+行内删除钮）；tag_guard 本地预检（空/超64/分隔符）+4 单测正反覆盖；真机 tag-verify 正反案例过（建/列/删/删不存在 404；空名 400）；发现服务端不拒逗号分隔符（Q 项）；dev01 插件 FAILED 自愈（依赖栈重建后须重启 server）。
- 构建环境根治+全绿回归（2026-12-06~07）：plugins/cache 漏写 relativePath 致全量构建必崩（19 模块唯一漏网）——修复后 validate/package 全 SUCCESS；dev01 回填正式产物重启（16 插件 UP）；七冒烟全绿（门 1+media 14/0+music 9/0+vision 9/0+learn 8/0+book 2/0+docs 10/0，FAIL 0）——SEC 真实 MySQL 回归面在正式构建态收官。
- 域冒烟第四批收官（2026-12-06）：docs-smoke PASS=10 FAIL=0（octet-stream 上传+块 CRUD+404 gone；5 连脚本修正均为脚本侧）；dev01 真机冒烟八域全通（门 1+media+music+vision+learn+book 读口+docs）；office 端点未注册无冒烟可写（契约实证）。
- 域冒烟第三批（2026-12-06）：learn-smoke PASS=8 FAIL=0（decks/review/stats+卡组建删往返；DELETE 口径 204）、book-smoke PASS=2 FAIL=0+SKIP（远程空书库读口已验证，不灌持久数据）；至此 dev01 真机冒烟覆盖门 1 与 media/music/vision/learn/book 读口，office/docs 待下批。
- 缺陷案例 B 修复关单（2026-12-06）：vision scan 改 resolveGalleryId 回退+body 键 galleryId（VisionEndpoints.java）；Maven 链被 cache parent 挡 4 次失败后改 javac 热修+dev01 重启验证；SCAN=ok（6 objects）、vision-smoke 8/0、清单案例 B 关闭。
- 域冒烟第二批（2026-12-06）：music-smoke PASS=9 FAIL=0、vision-smoke PASS=8 FAIL=0（scan 步因已知缺陷 SKIP）——两域读口与属主写口真机 MySQL 全通；新增缺陷案例 B：vision scan 无 body 走 requireRole 无默认图库回退→403（源码实证，修法=改 resolveGalleryId 回退）；脚本归档 .task-memory/sec-reg/。
- 真机回归批（2026-12-06）：dev01 四容器部署（server/mysql/redis/rustfs，18081）；SEC 门 1 回归 LOBBY_EXIT=0（同步域租户隔离+管理端 403+契约基线 38 条全覆盖，真实 MySQL）；media-smoke 7 PASS 1 FAIL（upload 500=S3 endpoint 读到 localhost:9000，注入 env 未生效，日志证据在手待修）；发现 register 开放且首用户 bootstrap admin（与 Q2-a 双态口径待核）。
- 原型容器化部署到 dev01（2026-12-06，硬规则 15）：复用共用容器 hermitix-prototype（nginx:alpine 18080），本工作空间以 htpc 子路径落位；验收 http://10.110.120.10:18080/htpc/ 返回 200 且 53 页+封面 CTA+域切换器实测正常。
- 修复原型切域后点不回与 topbar 布局不一致（2026-12-06）：域切换器 wrap 幂等移除（原双 sync 叠加致点击目标错位）；stripGlobalNodes 清页面自带全局件加全局四件（域切换+头像+搜索+通知）无条件统一补齐；52 页结构审计一致。五门禁全绿。
- 封面进入 CTA 与门禁整改（2026-12-06）：封面头部加「进入跨域首页」主按钮与「看原型导览」次按钮加操作提示行；初版 btn-brand 未定义类被 proto_check 抓即改；五门禁全绿。
- 原型 topbar 统一重建（2026-12-06，响应用户「按钮还是少了 全部重新调整」）：各页 topbar 尾部由 JS 统一重建——spacer 后统一顺序=原页按钮原位+域切换器+全局三件（搜索/通知/账号，缺则补有不重）；52 页结构一致、切域不丢按钮。五门禁全绿。
- 修复原型资源版本线（2026-12-06）：hifi.css 引用一直停在 v=c 导致用户端切换器按钮无样式塌隐（JS 侧 52 个 wrap 全在，非逻辑缺陷）；css/js 引用对齐 v=r，实测按钮可见。
- 原型域切换器移至 topbar 右上角（2026-12-06，响应用户反馈）：侧栏去 chip 行改「固定区+当前域唯一组+原型导览」并收窄 232→196px；域切换=每页右上角一个按钮（当前域名加箭头）弹出八域菜单，选域即切。文档五门禁全绿。
- B8 缺口域补齐（2026-12-06）：办公/学习/文件管理三域原型 12 页（P40~P51）+封面十二卡；05 卷路由表加 12 行、计数 39 订正为 51、原「三域不进桌面口径」段订正为已纳入；需求三域说明补原型映射；用例映射表加 12 页行加 3 场景行。文档五门禁全绿（proto_contract 51/51/17）；浏览器实测八域 chip、新域导航正常。
- 原型侧栏 chip 化+域缺口盘点（2026-12-06）：侧栏改五域 chip 一步切域（无二级面板）；盘点确认项目七域（办公/学习为原型缺页缺口，代码线已交付）。hifi.js/css 改，实测通过。
- 原型侧栏单域上下文改造（2026-12-06，响应用户指令）：侧栏=当前域导航（05 卷 NavRail 口径）——固定区+切换域按钮（五域面板）+当前域唯一组（带当前标记）+原型导览；hifi.js 模块重写+hifi.css 切换器样式；另增 serve.py（no-store 预览服务器，根治浏览器缓存旧版）。浏览器实测五步通过。
- 原型侧栏域切换改造（2026-12-06，响应用户实机指令）：39 页平铺侧栏改「固定区+六域可折叠组」（05 卷口径）；index.html 侧栏占位化+hifi.js Sidebar 模块+hifi.css 域分组样式；浏览器实测通过。
- M7-h 图片域批量多选批（2026-12-06）：UI 增批量三请求加 BatchDone、多选钮加批量工具条、多选态 toggle（磁贴 ✓ 前缀）+两步确认批量删除；app 桥三分支直调域 batch_*（PhotoSelection DTO、BatchSummary.ok 透传、筛选相册取目标）。Rust 六门禁全绿（test 1051 passed 0 failed）加五门禁全绿。
- M7-g 放映配置面板批（2026-12-06）：UI 增 SlideshowConfig 请求加 SlideshowConfigSaved 回执、放映配置行（间隔/顺序 DropDown 加循环/解说 CheckButton，login.rs 同款范式）、变更即提交、interval_secs_at 纯函数单测；app 桥增配置槽加落槽分支（五项映射域枚举，sanitize 归域），StartSlideshow 从配置槽取。Rust 六门禁全绿（test 1050 passed 0 failed）加五门禁全绿。
- M7-f 图片域幻灯片放映批（2026-12-06，VIS-16 闭环）：UI 增放映五请求加两事件、放映叠加层（图片/标题/进度/四钮）、slideshow_caption_line 纯函数单测；app 桥增 slideshow 会话槽加 thumb_paths/items 两缓存表，六分支（开始=时间线快照建域会话、切换/步进/退出/tick 直转域会话、投影含当前张缩略图路径）。域 SlideshowSession 持有顺序/计时/循环，UI 只渲染。Rust 六门禁全绿（test 1049 passed 0 failed）加五门禁全绿。
- M7-e 图片域打标签批（2026-12-06）：UI 增 AddPhotoTags 请求+PhotoTagsChanged+标签工具行+parse_tag_list 纯函数单测（分隔/去重/上限10）；目标=查看器照片。app 桥直调域 add_photo_tags。Rust 六门禁全绿（test 1048 passed 0 failed）加五门禁全绿。
- M7-d 图片域分类与打标批（2026-12-06）：UI 增分类 CRUD 三请求+打标/去标两请求、CategoryMutated 与 PhotoCategoryChanged 两事件、分类工具行五钮；重命名/删除对当前筛选分类，打标/去标=筛选分类加查看器照片（复用 membership 分差提示）；app 桥五分支直调域函数（mark 单片包装 from_ref）。Rust 六门禁全绿（test 1047 passed 0 failed）加五门禁全绿。
- M7-b 图片域相册 membership 批（2026-12-06）：UI 增加入/移出相册两请求+AlbumMembershipChanged+工具行两钮+membership 纯函数单测（目标=当前筛选相册加查看器照片，缺一向导禁假操作，筛选态自动回刷）；app 桥两分支直调域函数。Rust 六门禁全绿（test 1047 passed 0 failed）加五门禁全绿。
- M7-a 图片域相册写侧批（2026-12-06）：UI 增 CreateAlbum、RenameAlbum、DeleteAlbum 三请求与 AlbumMutated 事件、相册工具行（重命名与删除对当前筛选相册）、album_name_guard 单测；app 桥三分支直调域函数（服务端先行加同事务镜像）。Rust 六门禁全绿（test 1046 passed 0 failed）加五门禁全绿；drill 与 membership 批量留下一批。
- M6-e 小批歌词面板（2026-12-06）：UI 增 LyricLine、LoadLyrics 与 QueryPosition 两请求、三事件、歌词钮与面板、lyrics_markup 纯函数（活跃行加粗+Pango 转义+空占位）、两单测；app 桥增 lyrics 缓存与 load_lyrics（本地缓存读转 parse_lrc，无 LRC 显式反馈）、QueryPosition 走域 active_lrc_index 唯一真相；500ms tick 面板隐藏即停。Rust 六门禁全绿（test 1045 passed 0 failed）加五门禁全绿。
- M6-e 第三批 Guard 插桩意图登记（2026-12-06）：UI 增 GuardNotice 事件（降级/恢复均播报禁静默）；app 桥增 guard 字段，play_track 起播前 request_exclusive（Granted 静默、DegradedShared 播报）；边界=请求期决策，GuardSink 异步回调与跨域真裁决归后续批。Rust 六门禁全绿（test 1044 passed 0 failed）加五门禁全绿。
- M6-e 第二批播放传输接线（2026-12-06）：UI 层增 PlayTrack/Pause/Resume/Stop 四请求+PlaybackState 事件+播放传输行（摘原未接线态行与 play_disabled_hint）+playback_state_text 四态单测；app 桥增 mpv_session/playing_id/audio 三字段与四分支（stream_link→presign→mpv 起播单会话、取出会话 set_paused 防跨 await 持锁、Stop 优雅退出、not-feature 显式降级）。禁假播放纪律保持（mpv 缺失=显式失败）。Rust 六门禁全绿（test 1044 passed 0 failed）+五门禁全绿。
- M6-e 音乐播放后端施工第一批（2026-12-06，方案 A）：新增 app/src/music_backend.rs 312 行（mpv 可用性探测、音频设备枚举纯解析加探针、MpvMusicSession 外挂会话=stdin quit 优雅退出加 Drop 强杀禁孤儿加 AV 进度行加 stderr 环诊禁外发、MpvAudioOutput impl 域 AudioOutput）；hermitix-media parse_av 开放 pub 复用唯一真相；4 单测全绿。附带修复 M6-d 遗留 sqlx user_message 编译缺陷（music 特性编译验证空档补验）与 main.rs mod 门禁误吞；Rust 六门禁全绿（test 1043 passed 0 failed）加五门禁全绿。
- M6-e 音乐播放后端批派工立项（2026-12-06）：源码实证 player.rs 传输面全家桶已交付、AudioOutput 仅 2 方法且 FakeOutput 唯一实现（B1 域禁音频依赖、真实现归 app 层）；派工要点落盘三案比选（A=app 层 mpv 子进程加 IPC 零新依赖沿用 media 范式【建议】/B=rodio 加 cpal/C=WASAPI 直编）+施工面预测+六条返工红线+验收判据；A/B/C 属执行层选型待用户点头后开工，本批只立项不施工。
- M6-d 音乐域歌单批施工收官（2026-12-06，L1~L4 一笔过，5f3048f）：hermitix-ui/src/music.rs +382（PlaylistItem DTO、MusicRequest 6 变体、MusicEvent 3 变体、MusicView 2 变体、歌单工具行四钮、render_playlist_rows、写后自动回载、六冒烟钩子、7 条纯函数单测）；app/src/music.rs +125（6 分支编排；歌单曲目=list_playlist_tracks 本地源+get_track_visible 补齐他人镜像跳过；四写=域函数 outbox 同事务）。六条红线：D-MUS-03 容纳/planned 本地源/桥禁直连/DTO 不泄属主/未登录显式失败/app 零业务逻辑。Rust 六门禁全绿（test 1043 passed 0 failed）+五门禁全绿（148/107）。
- app 音乐/图片桥逐文件审计+M6-d 派工立项（2026-12-06，0c000d5）：music.rs 299 行与 vision.rs 589 行逐字审完（净零缺陷零改动；R5 红线适用范围=app/src/main.rs 入口文件非整 crate；app/src 全 11 件审毕）；M6-d 派工要点立项（域层 14 函数已交付、app/UI 零歌单接线=施工面）。
- 用户文档四卷规则 9 自审完成（2026-12-06，107e4a5，315 行逐字）：实修 6 处（卷三/卷四 20+ 行表格前导空格归一、跨域首页页叠字、彻底清除路径 soften、F12/F10 键位断言如实弱化、Ken Burns 中文化、双空格清理）；表格完整性机校 0 问题+五门禁全绿。
- 用户文档卷二三四卷首产（2026-12-06，2e4192a，B4 册件四卷全部交付）：卷二日常使用按域 105 行、卷三家长治理 63 行、卷四排障与恢复 59 行；四要素齐、数值与方案卷对表无虚假承诺（D-VIS-01/D-MUS-03/ADR-008 如实降级话术）。
- 用户文档卷一内容首产（2026-12-06，6772b8c，B4 册件开工）：01-安装与首次配置.md 88 行；立项说明状态更新为内容产出进行中、排期与 06「standard 发布前完稿」对齐。
- 404/403 属主失败码口径盘点与统一建议（2026-12-06，0f90d19，源码实证待终裁）：九插件检索实证两派（404 派=music/book/learn/auth 会话；403 派=vision 十处+auth 角色权限；lobby sync 无分歧；file-plugin 实证未建）；缺陷清单新增 §5 口径盘点+三案建议（A 统一 404 推荐/B 双轨/C 仅文档明确）+影响面备忘。
- B2b 战略层加深批（2026-12-06，c9e0f90，承「继续」指令）：九域说明补齐——通用基础补 §5 全局上下文映射关系图+§6 壳级 DomainEvent 四变体表；八业务域各补 §5 领域事件清单；顺手订正通用基础 6→9 SQLite 与音乐域表格前导空格。
- 代码线回归修复（2026-12-06，f6777a9）：cargo fetch 重建 offline 注册表缓存（chrono 回笼，doctor/clippy 转绿）；s15_contract_gate.rs 旧 docs 路径断裂修复（交付方案/领域细分→需求文档/领域细分）+ 全代码树 23 文件 29 处 stale 路径注释改写；fmt/s15-gate/full test 复跑全绿，Rust 六门禁整链恢复（跨线教训：docs 目录重构批须双线门禁都跑）。
- 补钉（2026-12-06，05e1d81）：契约盘点 SEC 收敛批交接文档 R-ref 违例修复（红线 6 第八次同型）+ srv-test 失联登记（root@10.110.120.10 不可达：ICMP 100% loss、SSH timeout）。
- 目标终局登记笔（2026-12-05，e9969cd）：重构工作计划内 B1~B4 全部收官（goal-240ded94 完成判定）；终局证据=五门禁全绿+Rust 六门禁恢复+规则 9 约 9500 行+SEC 源码收敛+git 1040 笔与 gitee 0/0。
- 契约盘点 SEC-02/03/04/06 源码收敛批（2026-12-05）：music 6/8/1→12/2/1（D-MUS-01 读 5 行+D-MUS-02 三写→verified，Visible mapper+属主校验源码实证；D-MUS-03 裁决不改保留 diff）；book 2/4/0→6/0/0（findByIdVisible/searchVisible+upload searchVisible）；三元组（md/JSON/README）+缺陷清单回填；srv-test 规则 11 前置验证通过（SSH 免信/data/Docker/939G）。五门禁全绿。
- 质量保证册+原型 README 规则 9 全量逐字重审（2026-12-05，约 560 行；**规则 9 审核队列收官，docs 树无未审节点**）：根因修复 2 处（两门禁脚本 json write_text 补 newline 参数=JSON 翻面 CRLF 根治）；行尾归一 2 处（追溯审计.json、质量门禁.md）；实修 17 处（质量门禁 12=范围/路径×2/场景链 SC 化/规则表补 3 行/补 G6/P5 已终签/研发流程引用标注；二十问 2；自洽单 1；原型 README 1）+审计报告 3 份加时点注记。五门禁全绿。
- ADR×10 决策记录册规则 9 全量逐字重审（2026-12-05，171 行读完）：实修 5 处（ADR-004 六文件→九文件；ADR-013 ffi 第 11→规划位 13；ADR-005 DomainEvent 三变体→四（+SessionHandedOver=F12）；ADR-013 ADW typo；ADR-001 meta.db 实例表→registry profiles.port+TCP 绑定）。编号账核验无缺件（009/010 预留、012 计划件在域稿）。五门禁全绿。
- 代码目录与文件布局稿规则 9 全量逐字重审（2026-12-05，212 行读完）：实修 8 处跨 2 文件（M0 骨架 stale→12 成员已交付执行态、crates 树补 learn/ffi=13/files=14、组件 44→45、Ctrl+K 已注册域、对账表 crate 口径、路径大小写、00 book.db 摘要 5 业务→4 业务+6 张实测）。五门禁全绿。
- 平台矩阵稿规则 9 全量逐字重审（2026-12-05，254 行读完）：实修 14 处——§9 对 02~07 卷 10 行移交点逐条核验后全部标「已汇编」+证据行号（#22 汇编并入转归档）；配额六级；GTK 组件 44→45；03 行号指针改节定位。PLT/Q-PLAT/M8 三对簿记核验一致。五门禁全绿。
- 00 主文档规则 9 全量逐字重审（2026-12-05，728 行读完；SPS 主卷收官）：实修 31 处（八卷行数 stale→机校实测、计税 prose 48/30/24/8→10、九库 stale 12 处、配额六级、Host 列表+组件 45、M0/M5 出口订正、adad typo、Alt 1~7、X12 Q9 终签、环境五层+srv-test、附录 A 12 crate 已交付）。docs 核心节点规则 9 覆盖齐全（00+01~06+原型+B1~B4）。五门禁全绿。
- 01 需求主卷规则 9 全量逐字重审（2026-12-05，772 行读完）：实修 9 处（R3-M2 计税 stale 54/29→55/28 终态、FM-WK-SC13 会员→成员 typo、§7.2 六项 Q1/Q2/Q3/Q6/Q8/Q9 补 2026-11-27 已终签标注+表头订正）+06 配套订正 2 处（M5 入口条件「命名终裁」销项=已于 11-27 终签 /api/books 基线，上批漏网本批对账抓出）。五门禁全绿。
- 06 实施运维卷规则 9 全量逐字重审（2026-12-05，524 行读完；**规则 9 审核队列清零**——02~06 五卷 4130 行+B1~B4 交付物 4383 行=8513 行全覆盖）：实修 11 处（五域→七域×2、M0 出口 crate 执行态订正、COM 钩子 standard/full 口径×4、full 渠道补 office/learn、配额看板补 office 2G、周数汇总补注、§1.0 新增 srv-test 远程测试机行）。五门禁全绿。
- 05 前端实现卷规则 9 全量逐字重审（2026-12-05，606 行读完）：实修 16 处（域层 crate 列表+矩阵+徽标+MediaCard 补 office/learn、last_active_domain 订正为 [shell] carve-out、组件 44→45、Alt+1~5→1~7×3、设置域专属补 office/learn、联调顺序补两步、39 页口径增注扩展域承载）。五门禁全绿。
- 03 数据模型卷规则 9 重审·第二批（2026-12-05，1043/1743 行，全卷收官）：实修 8 处跨 2 文件（lesson_resource CHECK 补 files、office format 注释 17→15×2+办公架构稿同源订正、删序 6 库→8 域库+meta、§5.2 幂等键行按 04 §3.4 实证订正、配额五级→六级+&R-11）；D-LEARN 编号链核对无漂移。五门禁全绿。
- 03 数据模型卷规则 9 重审·第一批（2026-12-05，700/1743 行）：实修 10 处（continue_items/thumbnails CHECK 补 office、migration_ledger 注释补三新域、§1.3 6→9 库、输入行路径订正（需求分册旧称→现行树路径）、6+1→9+1、7→8 域库、bullet 格式×2、photos EXIF 注释归因误引订正）；下批续读 1043 行。五门禁全绿。
- 02 系统架构卷规则 9 全量逐字重审（2026-12-05，610 行读完）：实修 22 处——v2 扩展域投影缺失收敛（6 库→9 库×6、5×domain→7×domain×2、mermaid 两图补 office/learn/files、模块表补 files 行+ffi 标规划、选型 4 与裁决 16 回填 12 crate 实测态、演进阈值 5→7）+sync 契约行 stale（items/client_seq/batch_id→changes/version/force、entities[]→entities:map，对齐 04 §3.4）+归档路径订正。五门禁全绿。
- 04 接口契约卷规则 9 全量逐字重审（2026-12-05，547 行读完）：实修 7 处（§9 行 16 表格结构损坏整行重写+衍字；§9 行 1/§4.2 vision 计数 stale 42/3→43/2 随 SEC-01；Host 域列表三处补 office/learn；EXTERNAL 502 释义 stale 去 Steam 例词；§3.4 衍字）；登记 §5.2/§5.4 双计时器观察项。五门禁全绿。
- 04 接口契约卷汇编期修正核验（2026-12-05）：T-* 汇编期回填闭环——核验 6 项已回填无动作；实修 2 项漏项（「multipart」旧稿三处按服务端源码实证订正为三者均非 multipart；lobby steam 错误码 502→500）；新增 04 §4.4 读路径属主缺口注记段（SEC-04/06 修复后口径，status 收敛待后端重测）。五门禁全绿。
- 审核 sweep 批次 3b（2026-12-05，规则 9，批次 3 收官）：音乐/书籍/游戏契约盘点+视频分类管理模块 805 行逐字读完；修订 2 处（分类管理模块拟用端点撞号 MEDIA-43→44~46/46~47→47~48、契约基线 54→43 端点口径错）；**重大登记**：music（6/8/1）与 book（2/4/0）契约盘点三元组未随 SEC-02/03/04/06 服务端修复收敛（缺陷清单记已修复、盘点表仍记修复前 diff）——只登记不擅改，收敛笔须以修复后源码重测为前提。五门禁全绿。
- 审核 sweep 批次 3a（2026-12-05，规则 9）：通用基础/视频/图片四份 551 行逐字读完；修订 3 处（README vision 状态 stale 42/3→43/2 随 SEC-01 修复订正/衍字/尾注计数 9-8→7-10）；登记 404/403 口径分叉待服务端线。五门禁全绿。
- 审核 sweep 批次 2（2026-12-05，规则 9）：学习域+文件管理域六份 2027 行逐字读完；修订 5 处（LOS-05→LRN-05 编号错字/旧机硬编码路径→相对路径/衍字/繁体混入/§5.3 gap 标题 stale）；登记批次 3 待审 1356 行。五门禁全绿。
- 审核 sweep 批次 1（2026-12-05，规则 9）：办公域三份文档 1000 行逐字读完；修订 2 处（OFF-15 MoSCoW 矛盾收敛=用户终裁④为准；导入映射表错字）；登记剩余待审 3053 行（学习/文件管理/六基础域盘点）。五门禁全绿。
- 九域说明战略层逐字补读（2026-12-05，AGENTS 规则 9 全量）：6 域 12 处修订（四件套引言口径/嵌套括号/规划域状态/LOB 区间）；MED 23 vs 24 计数不一致登记待裁（牵动 112 总量，不擅自改需求册）；五门禁全绿。
- 文档目录三树分存重构（2026-12-05，AGENTS 硬规则 10）：交付方案/总树拆为 需求文档/方案文档/原型设计 三树 + 交接记录归交付成果（git mv 12 项，历史保留）；五门禁脚本路径迁移 + 全文 R-ref token 重写（三波残留清零）；README 重构；B1~B4 交付物逐字审核修正（08 状态/批次表/验收表、01 §0 落点、映射表噪声+SC 展开 bug）。五门禁全绿 124/107。
- 文档体系重构 B4（2026-12-05，08 计划收官）：07 卷增 GB/T 8567 测试册件要素映射头（§0 对表，11 要素）；用户文档册立项（新目录用户文档/，四卷规划+口径红线+验收）；08 §2/§5 回填 B1~B4 执行状态。五门禁全绿（123/107）。
- 文档体系重构 B3（2026-12-05）：新增用例原型映射表（用例-页-元素三向：39 页全量+SC-01~14 场景集合；页面/元素由原型 HTML 抽取、用例列由 05 来源列聚合含压缩记法展开）；proto_contract_check 扩列 G6（路由/场景/元素三重覆盖，负测实证）；顺手修正 B2 提交态一处 R-ref 违例与机校计数口径。
- 文档体系重构 B2（2026-12-05，全量）：01 卷增 GB/T 9385 SRS 规格头要素映射（§0）；九域说明补 DDD 战略层（限界上下文图/上下文映射/通用语言表/战术层摘要；办公/学习/文件管理新建说明）；check_docs 扩列 R-srs/R-ddd 两规则（负测实证生效）；双门禁 PASS 119/107。
- 文档体系重构 B1（2026-12-05，用户指令）：08-文档体系与编制规范立档（国标 GB/T 8567 册件骨架×GB/T 9385 SRS×DDD 领域层；册件映射表+G1~G8+B1~B4 批次+门禁扩列计划）+ README 规模口径订正（115 篇机校口径）与交接记录运行史声明。
- 音乐域第二批 UI（2026-12-05）：艺人→专辑→曲目两级 drill 浏览（面包屑路径 + 行点击下钻 + 专辑曲目复用曲目列表）；域 browse_artists/browse_albums/browse_album_tracks 本地优先读口。
- 音乐域首批 UI（2026-12-05）：曲库检索（镜像刷新+本地读）+ 收藏开关（本地累积先行）；播放后端未接线=UI 恒显态行、零播放请求（域 AudioOutput 仅测试替身）；music 域补 connect_with_tokens/connect_file/SqlitePool 再导出。
- 图片域删除与回收站（2026-12-05，D-VIS-01 客户端镜像兜底）：查看器删除两步确认（服务端硬删不可逆）+ 回收站模式（镜像行/剩余天数/行内还原带降级文案/清理已到期）+ 删除顺序纪律在域函数（先服务端确认后本地镜像）。
- 图片域写侧首批-上传入口（2026-12-05）：FileDialog 选路 → run_upload 即时上传（本地预检/流式 raw POST/终态）→ 三态反馈（进行中/成功自动回刷/失败带因）；v1 无队列持久化（UploadSession 编排留后续批）；run_upload Send 化（控制通道 borrow 先取值再匹配）。
- 图片域管理批（2026-12-05）：相册/分类清单浏览（本地缓存优先、空才回源同步）+ 按维度筛选时间线（galleryId/categoryId 服务端直读 + project_page 缓存镜像）；筛选横幅桥确认制（FilterApplied 才入 UI 态）；BrowseButtons 成束。
- 图片域首批 UI（2026-12-05）：时间线只读网格（刷新/加载更多，短批终止 T-VIS-03）+ 查看器叠层（详情+原图）；缩略图/原图字节走 B1 下载引擎落盘后 gdk 内容嗅探解码（presign URL 不喂控件）；vision client 增 connect_with_tokens（登录会话共享令牌库）+ db connect_file；UI/app/shell/pages 接线（vision+lobby 双渠道门）。
- size-gate 三渠道实测校准（REL-1 剩项）：minimal/standard/full 安装目录与 MSI 双上限由推定改实测标定（×1.15/×1.25 回归余量）；DLL 全枚举清单按现行 MSYS2 运行时闭包重录（61+4）；修复 dll_closure 系统目录判据缺陷（D-PKG-01：SystemRoot 形变下 System32 全家被误捆，105→61 DLL/91.7→44.9MB）。

### Added (方案阶段 2026-11)
- 融合方案 v1.0：docs/ 12 章体系（方案总览/架构/业务流程/API契约/功能点知识库 107 项/界面交互/组件库/代码结构/接入指南/发布流程/用户文档骨架）
- 质量门禁流程 PQ0~P5（07-质量保证）：机器校验 check_docs.py / 追溯审计 audit_trace.py / 冷读者二十问 / 红队四象限 / P5 终审材料包
- ADR-001~008：融合方案/资源互斥/多Profile/懒加载/四通道通信/Guard归属/可见性开关/系统集成
- 107 功能点：六域全覆盖 + 通用基础 16 项（含走查新增 COM-11~15、修订新增 COM-13/14）
- 业务流程 A~W 23 个（逐步可编码规格）；API 端点 53 个（统一信封+多设备复合键）
- 执行计划 80 张任务卡（0.5~2 人日，四要素齐全）+ 功能点→任务映射表

### Fixed (审计修复)
- 播放进度多设备覆盖（schema 复合主键 media_id+device_id）
- API 契约缺 13 个流程引用端点（§2.9 补录）
- stable=full 与 W3 骨架矛盾（ADR-007 功能可见性开关）
- 11 张卡链接层级/文件名规范/索引漏行（P1 机器校验 100+→0）
## [0.1.1] - 2026-12-03

### Changed
- 版本 0.1.1 发布（一键发版链：MSI/sha256 见 gitee Release）。

