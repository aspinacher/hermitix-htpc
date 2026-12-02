# hermitix-htpc 项目长期记忆（fusion-refactor）

> 逐轮审计档案（D 编号/判据串/方法论）见 `.task-memory/fusion-refactor.md` 与 `.workbuddy/memory/2026-11-2x.md`；本文件只留硬规则+架构裁决+进度基线。

## 硬规则（用户裁决，不得违反）
- 功能点为纲：方案驱动目标态契约；旧代码仅作①服务端契约事实证据②迁移追溯。
- 本地 SQLite 全缓存化（每 Profile=meta.db+8 域库）；服务端 MySQL+S3=唯一事实源；tokens.json(0600)/PIN/本地配置 carve-out。
- 目录名一律四字中文（docs/ 全树零例外）；五域词汇=视频/图片/音乐/书籍/游戏（crate 名仅代码层）。
- 幽灵完成防范：一切「完成」以 git show+工作区 ls/wc 双核验为准；成员写盘用 heredoc（单引号分隔符）+纯 ASCII 文件名+逐文件 wc 自验。
- 指认纪律：先按内容 grep 双核验再落盘。
- 交接纪律：每个可独立验证/交付的最小任务完成后立即交交接文档（七要素）；未达可交付状态不提前生成。
- C 盘临时目录禁令：全域禁 std::env::temp_dir()/裸 tempfile::tempdir()，走 hermitix-core::tmp 政策目录；.cargo [env] 钉 TMPDIR/TEMP/TMP→workspace target/tmp（D36 起 relative=true 相对解析，换机自愈；只赋值不建目录）；违规即 panic。
- 门禁：check_docs.py+audit_trace.py；xtask conflicts（11 条）；各 crate fmt/clippy/测试四门禁。
- s15 口径：md 数据行 split('|') 恰 13 段；server_ref 只收纯 `Xxx.java:数字-数字`；diff 行节标题须字面 `## 差异明细`。R-ref 门禁只校验 .md 引用；docs 间引用用仓内相对路径。

## 架构裁决要点
- 每 Profile SQLite 分域缓存；meta.db 唯一跨域存储、启动只开 meta.db 懒 ATTACH；token 不入库。
- 两步走：lobby/media/vision/learn/music/book 首发 sqlx 藏 trait，W4+ rusqlite 重写（B3 豁免六域含 book）。
- 契约基线=服务端实测 54 端点；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载；端口 47850。
- 渠道=编译期常量+运行期 experiments；MSI/AppInstaller 分发，便携 ZIP 被否、ZIP 仅备份。
- WS=tokio-tungstenite；音频互斥=后到者胜+降级共享+退出恢复无爆音；presign JSON 900s；media_mark push-only、unknown entity 永驻 pending；history=limit(50) 域内双轨。
- 跨域 DELETE 收口（D31 修订）：net Host 信封 JSON 失败一律落 classify_status(status)（Decode 只能来自传输层、可发生于 5xx）；四域 client 删 Decode=>Ok(None) 分支、settle_delete 唯一收口；media 为 Raw 信封保留原分支。
- 属主隔离口径（第 14 轮 SEC 批）：vision 相册非属主 403/缺失 404；music/book 契约无 403→统一「不可见=404」；music 可见性经 music_track.user_id EXISTS 派生（artist/album 无 user_id 全局共享）；book 进度读写前置可见性校验、upload dedup 按属主作用域。

## 进度基线（2026-12-02，RT-6 收官）
- 批次序 M1 net/M2 lobby/M3 media/M4 vision/M5 learn/M6 music/M7 book；七域精读审计+打磨轮全收官（测试数详档案）。
- xtask/app（D32-D35）、scripts/CI（D36-D37）打磨轮收官；s15 契约门禁 2/2 PASS，learn/files/book 已入 s15 DOMAINS。
- server 审计：D38 聚合上限 16MB→128MB；D39-D45 修中间件、Lobby 同步/归属、目录更新与 Remember Me 轮换；Maven 19 模块绿。
- 第 14 轮交接续跑收官：SEC-01 bc3b231（vision albumPhotos 非属主 403+行尾归一单 hunk）/SEC-02+03 b011aa6（music Visible mapper 族+六读口+歌单三写 404）/SEC-04+06 5965d40（book 读隔离+进度前置校验+dedup 属主作用域）；红绿证据齐；19 模块 reactor BUILD SUCCESS 44s；双文档门禁 PASS。
- GTK 外观两批收官：8966f52（三主题四档+PreferencesWindow，进程内）；c8cd1c9（core profile/config 按 Profile 持久化+GTK/app 接线+六进程隔离验证；配置=profiles/<p>/config.toml 属本地偏好 carve-out；保存失败 smoke 注入式验证）。
- 阅读/语音批 RT-1 收官：3e74402（book 新增 epub/page/local 三模块——EPUB 纯内存解析、字符预算分页、BookLocalStore 门面；reader Typography 重对齐 05 §368 四旋钮 font_size12..32/line_height1.2..2.0/margin0..0.25/theme light-dark-sepia + effective_font_size=clamp(font_size×font_scale,12,32) + is_large_text≥18px，旧三字段不兼容直删；workspace quick-xml 0.41 + xtask 白名单 30→31）；120 测试全绿+四门禁 PASS；文档笔 cc11074（交接记录/阅读底座.md）；踩坑存档：quick-xml 自闭合=Event::Empty 须双形态收集、unescape_value deprecated→normalized_value(Implicit1_0)。
- 阅读/语音批 RT-2 收官：3193c4e（app/src/speech.rs 314 行——纯函数 sapi_rate/sapi_volume 不挂 cfg(windows) 跨平台可测 + SapiSpeechOutput：MTA 一次初始化+CoCreateInstance SpVoice、Mutex 全串行+unsafe Send/Sync 三要点论证、Speak 带 SPF_ASYNC|SPF_PURGEBEFORESPEAK 起播即返、stop=空 HSTRING+PURGE、is_speaking=GetStatus.dwRunningState；default_speech_output() Windows→SAPI/非 Windows→SilentSpeechOutput；workspace windows features 加 Win32_Media_Speech、app windows 依赖 optional+book 绑 dep:windows）；6/6 测试（含 3 个真构造 SpVoice 零发声行为测试）+四门禁 PASS；文档笔 22909e5（交接记录/语音合成后端.md）；踩坑存档：CoCreateInstance 双泛型须显式 ::<Option<&IUnknown>,T>、CoInitializeEx must_use→let _=、clippy doc_lazy_continuation 编号列表续行须空行。
- 连带修复 1200e99（learn 测试时序，非 RT-2 引入）：resume grade 改真实 Utc::now（fixed_now+SQLite 'now' 时间炸弹）；mirror 第三次 sync 前 sleep 5ms（upsert updated_at=strftime('now') 毫秒戳 vs pull_stamp 同毫秒→LWW Equal→cards_applied 偶发 0）；30 轮 workspace 复测零 flaky。
- git：本地 226 笔（b37966a 后）/代码 HEAD 与 gitee 齐平 0/0（C-1 4ebe4e4、C-2 35429b9、RT-1 3e74402、RT-2 3193c4e、RT-3 2c5f7e5、RT-4 327df20、RT-5 b37966a、RT-6 均已推）。
- 存储治理已交付（06-存储治理方案.md+清理工作空间.sh；节奏 T0→T1→T2 观察期后二次确认）。
- 批次 C-0 收官：4f5cb5e（docs/交付方案/领域细分/视频领域/分类管理模块.md——四层矩阵缺口分析+六维评分裁决选项 B 客户端优先两棒：C-1 分类 UI 零服务端变更→C-2 检索/批量/统计→C-3 标签（待实测环境）→C-4 审核/权限（待实测环境））。
- 批次 C-1 收官：4ebe4e4（18 文件 +2502/−86，六门禁+冒烟三模式全绿，workspace tests 880=858+22）。新增 ui/media.rs 1063 行（MediaPage+7 变体 MediaRequest+5 变体 MediaEvent+冒烟钩子）/app/media.rs 439 行（媒体桥：模块级 context() 自由函数——**MediaBridge 结构体已删**）/media/manage.rs 486 行（检索三纯函数+batch_assign/delete+history 统计聚合）。关键口径：D-C-01 令牌共享链 session_handle()→AuthAdapter::tokens()→MediaClient::connect_with_tokens；media.db=<profile>/cache/media.db，db::connect_file(&Path) 绕 URL 转义；lib.rs pub use sqlx::SqlitePool；子树筛选=本地 subtree_ids BFS；batch_assign_category(None) 域层先行拦截（服务端无法表达清空→P2）；DeleteCategory 本地同调用收敛。交接记录/视频分类管理.md。
- 批次 C-2 收官（零服务端变更，客户端两棒收尾）：DeleteItems 变体+批量条两步删除（D-C-07 复用，reset_delete_confirm 全事件分支复位）+访问统计卡（history 客户端聚合挂 Refresh：Loaded.stats；join cached 标注桥内 contains_key 复算；拉取失败回落空卡禁假数据）+format_stat_line 纯函数三态单测。冒烟坑 D-C-13：同回调连续两次 send_blocking 满槽 bounded(1) 会与主循环 receiver future 互锁→请求须跨回调/定时器排空。workspace tests 881=880+1（ui 35）；交接记录/视频批量统计.md。
- 阅读/语音批 RT-3 收官（hermitix-ui 阅读器窗口，纯 UI 零 app 桥）：reader.rs 新建 2688 行（域镜像族 D-RT-01 双跑单测 + ReaderRequest 11/ReaderEvent 6 协议 + ReaderPage GtkBox 树 + 冒烟钩子约 45 + 单测 21）；shell.rs PageContexts 上下文束（build 8 参超 clippy::too_many_arguments→成束非 allow）+ 独立全屏 ApplicationWindow（close_request/Escape/工具栏退出三入口收敛 composed on_exit→set_visible(false) 防销毁；win.reader action）；pages.rs books_page 打开阅读器入口（None=显式未启用）；theme.rs READER_PALETTES 三阅读主题令牌+单测；app/main.rs reader_context() 恒 None（RT-4 翻转点）。workspace tests 903=881+22（ui 57）；六门禁+冒烟三模式+全渠道编译全绿；交接记录/阅读器窗口.md。
- 阅读/语音批 RT-4 收官：327df20（10 文件 +1900/−26）。新建 app/src/reader.rs 1198 行阅读桥（会话令牌快照→BookClient::connect_with_tokens(D-RT-12 镜像 C-1 D-C-01)→read_link presign→格式守卫（仅 EPUB，pdf 显式拒）→DownloadTask Interactive 落盘 <profile>/cache/book/{id}.epub（connect_file D-RT-18 绕 URL 转义，镜像 C-1 media）→BookLocalStore::open_epub→Loaded；进度端口共享 InMemoryProgressStore 读/写同实例（meta.db §3.2 后置注入点）；书签两态 gate 读 user_id live cell）；core/config.rs +444（[book]/[tts] 段（段名实测非 [reader]）+save_reader_prefs/save_tts_prefs+update_section 泛化键级重写+6 单测；段头缺席静默 None/键不齐才 warning；DTO 原语透传钳制归域）；book/client/mod.rs +34（connect_with_tokens+单测）；book/db/mod.rs +27（connect_file+中文名单测）；app/session.rs +49（UserIdCell=Arc<std Mutex<Option<String>>> D-RT-14——UI crate 不引 tokio 全链 std、GTK try_lock、tokio 短临界区 unwrap 禁持锁 await；登录回填 UserInfo.user_id/登出清；渠道门消存量死码）；app/main.rs +55（speech cfg 收敛 feature="book"、reader 桥接入、reader_context 双生）；ui/reader.rs +41（current_user_id+Loaded 分支 schedule_repaginate 首排补发）。新口径：D-RT-13 ConfigStore 权威源（executor 每请求现读快照覆盖载荷同名字段、**持久化先于快照**、同值跳过）；D-RT-15 首排视口缺口=Loaded 空 pages+防抖 Repaginate 回填真页表零协议变更；D-RT-16 锚点重排 ANCHOR_CHARS=12；D-RT-19 **TTS 惰性构造**（GTK 主线程 STA 与 SAPI MTA CoInitializeEx 冲突致 GDK OleInitialize failed 致命——冒烟实测；首播 tokio 线程 get_or_insert_with 构造 Option<Box<dyn SpeechOutput>>）；D-RT-20 generation 守卫+TTS_MIN_SEGMENT_SPEAK=400ms 保护窗（P-TTS-01）。门禁：fmt/clippy 四渠道全净；app 17/17、core 30/30、workspace 926/926；xtask 11/11；docs 74/107 PASS；冒烟三模式全 exit 0（lobby+book，导航含 BOOKS_ID）；交接记录/阅读宿主组装.md。
- 阅读/语音批 RT-6 收官（app 侧媒体键钩子，零服务端变更）：crates/hermitix-ui/src/media_key.rs 新建 +376——纯映射层 key_event_action（VK 主匹 + vk=0 扫描码回退 + LLKHF_UP/INJECTED 过滤 + 仅 key-down 消息）7 单测 + Windows WH_KEYBOARD_LL 会话级钩（MediaKeySession 守卫：hermitix-media-keys 消息泵线程 + Drop 停钩 join；attach 经 connect_map/unmap 仅阅读器沉浸窗可见期装钩；钩内只 try_send 禁阻塞，通道满放行一次系统默认，命中键吞掉抑 OSD）。方案选型：窗子类化（GWLP_WNDPROC/WM_APPCOMMAND）需 gdk4-win32 入册受白名单约束且不满足「无替身」prong（且 gdk4-sys 无 win32 符号 FFI 否证）→ 选定 LL 钩（windows 已入册 INFRA_REGISTRY_OK 32→33）。映射：音量上/下→turn（同方向键：边界沉默+翻页重置跟读会话）；媒体 Next/Prev/Stop→TtsNext/TtsPrev/TtsStop（域层 D3 门控 Idle no-op）；播放暂停→submit_tts_toggle（同 T 键）；音量静音不映射。硬件边界：标准/USB 键盘 VK+扫描码双通路到 LL 钩（AHK 先例），非标 HID 遥控器消费页内核即弃。reader.rs handle_media_key 分发收口 + inject_media_key 冒烟钩；shell.rs attach 接线。冒烟链扩段（媒体键翻页五断言 + TTS 动作三断言，态不被同步改写）。坑：windows 0.58 flags 是 KBDLLHOOKSTRUCT_FLAGS 须 .0、SetWindowsHookExW 返 Result；**verify 模式不得附 HERMITIX_SMOKE_EXPECT_SERVER**（模式 1 尾部故意清服务端地址，server 断言仅显式提供 env 时执行；误附 abort 勿误判回归——HEAD worktree 比对 all-features 存量 75+50 死代码告警一致）。门禁：fmt/clippy 四渠道净；workspace 默认 918、all-features 933；ui lobby+book 65/65；xtask 11/11+32；docs 三门禁 76/107 PASS；s15 2/2；冒烟三模式 3/3 exit 0；交接记录/媒体键钩子.md；D-RT-03 销项。
- 阅读/语音批 RT-5 收官（冒烟断言链+契约回填，零服务端变更）：ui/app.rs +190/−8——reader/reader_window 顶捕获+run_login_checks 内预克隆（reader_for_poll/reader_window_for_poll/window_for_poll）+终态调用+模块级 run_reader_checks 全文 L532-703（fixture "b1"《春江花月夜》3 页 2 章 chapter_starts [0,2,3] total_pages Some(3)；断言链九段：首排/翻页边界沉默/tap(0.98)右缘+tap(0.5)工具栏/面板互斥单开/夜间可逆/四旋钮钳制+effective_font_px==30/书签未登录直拒/TTS 三态 inject/收尾 set_visible(false)）；smoke-ok 文案更新。D-RT-22 E0507 根因=轮询 move 闭包按值捕获非 Copy 句柄致外层升格 FnOnce（预克隆消解，同 login_for_poll 范式）；设计原则=同步段可验（异步回合同步块不可见→一律 inject 直渲 UI 态机，真 presign/真出声不进冒烟）。契约盘点.md §4 追加 T-BOO-09 客户端实现态回填（只登记实现态不动 §3 服务端口径/status 三态）。坑：**冒烟二进制陷阱**——build -p hermitix-ui 只产 lib，跑 app 壳须 --no-default-features --features media,vision,book,lobby 重建，否则旧文案假阳；standard 无 book 链诚实跳过。门禁：fmt/clippy 四渠道净；ui lobby+book 58/58（链挂钩子非 #[test] 与 HEAD 持平）；workspace 默认 911、all-features 926；xtask 32；check_docs 75/107、audit_trace、s15 gate PASS；冒烟三模式 3/3 exit 0；交接记录/阅读冒烟回填.md。

## 剩项/待裁
- 批次 C 剩项：客户端两棒（C-1 分类 UI / C-2 批量删除+访问统计）均已收官；C-3 标签管理（服务端 tags+迁移+契约扩列+基线快照）与 C-4 上传审核/权限控制均阻塞于真实 MySQL 实测环境。契约缺口 P2（本批新增）：批量清空分类（域层已拦截禁假功能）、分类移动、分类排序写入口、/api/media q 参数。
- GTK4 初始工程/布局重设/外观三主题四档+PreferencesWindow+按 Profile 持久化均已交付。UiMsg 通道、翻页三输入面与媒体键仍后置；APP_ID/smoke 钩子待裁。W4+ rusqlite 重写批。
- 阅读/语音批剩项：RT-1~RT-6 六批收官（底座/语音/UI 窗/宿主组装/冒烟回填/媒体键钩子；D-RT-03 音量键翻页 RT-6 销项，实机键回归待上真机）；UiMsg 通道/APP_ID 终裁仍后置；P-TTS-01 400ms 最短发声窗待真实设备回归；P-BOO-12 分页 v1 字符估算（CHAR_ADVANCE_EM=0.85、ANCHOR_CHARS=12 经验值）待真实排版接入后降级；presign TTL 900s 余量折减/过期重取握手未接（T-BOO-02 开放，现每请求现取）。
- 契约缺口待裁：媒体收藏/取消转码/PIN 校验三件；cards/decks 本地读口无 user 过滤（D-BOO-01 同族）；addAlbumPhoto gallery 可见性。
- 合法待裁：Q1/Q2/Q9、EV 采购/时间戳、mDNS 终签。
- 内存治理剩项：P0 用户侧（.wslconfig 8G cap/Docker 限额/logs TTL/WB 升级）；P1 仓内（ws 命令通道限界/vision 上传流式）。
- 技术债：music/book 端点级回归 H2 基座未上真实 MySQL；上传 readAllBytes 全缓冲 P1（需 server-api raw API 变更）。
