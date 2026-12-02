# hermitix-htpc 项目长期记忆（fusion-refactor）

> 逐轮审计档案（D 编号/判据串/方法论）见 `.task-memory/fusion-refactor.md` 与 `.workbuddy/memory/2026-12-03.md`（新）；本文件只留硬规则+架构裁决+进度基线与剩项。

## 硬规则（用户裁决，不得违反）
- 功能点为纲：方案驱动目标态契约；旧代码仅作①服务端契约事实证据②迁移追溯。
- 本地 SQLite 全缓存化（每 Profile=meta.db+8 域库）；服务端 MySQL+S3=唯一事实源；tokens.json(0600)/PIN/本地配置 carve-out。
- 目录名一律四字中文（docs/ 全树零例外）；五域词汇=视频/图片/音乐/书籍/游戏（crate 名仅代码层）。
- 幽灵完成防范：一切「完成」以 git show+工作区 ls/wc 双核验为准；成员写盘用 heredoc（单引号分隔符）+纯 ASCII 文件名+逐文件 wc 自验。
- 指认纪律：先按内容 grep 双核验再落盘。交接纪律：每个可独立验证/交付的最小任务完成后立即交七要素交接文档；未达可交付状态不提前生成。
- C 盘临时目录禁令：全域禁 std::env::temp_dir()/裸 tempfile::tempdir()，走 hermitix-core::tmp；.cargo [env] 钉 TMPDIR/TEMP/TMP→workspace target/tmp（relative=true 换机自愈）；违规即 panic。
- 门禁：check_docs.py+audit_trace.py；xtask conflicts（11 条）；各 crate fmt/clippy/测试四门禁。
- s15 口径：md 数据行 split('|') 恰 13 段；server_ref 只收纯 `Xxx.java:数字-数字`；diff 行节标题须字面 `## 差异明细`。R-ref 门禁只校验 .md 引用；docs 间引用用仓内全相对路径。
- 用户级规则（跨项目，详见 user memory）：明确问题直修不要求复现；方案决策须先列选项+量化评分+推荐；反硬编码（配置/阈值/字典/种子数据禁写死）；不兼容旧代码（删旧实现不留兼容层）；发版零确认。

## 架构裁决要点
- 每 Profile SQLite 分域缓存；meta.db 唯一跨域存储、启动只开 meta.db 懒 ATTACH；token 不入库。
- 两步走：lobby/media/vision/learn/music/book 首发 sqlx 藏 trait，W4+ rusqlite 重写（B3 豁免六域含 book）。
- 契约基线=服务端实测 54 端点；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载；端口 47850。
- 渠道=编译期常量+运行期 experiments；MSI/AppInstaller 分发，便携 ZIP 被否、ZIP 仅备份。
- WS=tokio-tungstenite；音频互斥=后到者胜+降级共享+退出恢复无爆音；presign JSON 900s；media_mark push-only、unknown entity 永驻 pending；history=limit(50) 域内双轨。
- 跨域 DELETE 收口（D31）：net Host 信封 JSON 失败一律落 classify_status(status)（Decode 只能来自传输层、可发生于 5xx）；四域 client 删 Decode=>Ok(None) 分支、settle_delete 唯一收口；media 为 Raw 信封保留原分支。
- 属主隔离口径（SEC 批）：vision 相册非属主 403/缺失 404；music/book 契约无 403→统一「不可见=404」；music 可见性经 music_track.user_id EXISTS 派生（artist/album 无 user_id 全局共享）；本地读口镜像同一口径——music track 五读口+soft_delete user_id=? / playlist get_visible+写口属主收敛+曲目读口（user_id=? OR shared=1 共建面）/get_track、get_playlist 保留为写路径原语（RT-9）；book 进度读写前置可见性校验、upload dedup 按属主作用域；learn cards/decks 本地读口双属主过滤（RT-7）。
- 密钥/会话：session_handle()→AuthAdapter::tokens()→XxxClient::connect_with_tokens（D-C-01/D-RT-12）；db::connect_file(&Path) 绕 URL 转义；cache/<domain>.db 落 <profile>/cache/。

## 进度基线（2026-12-02，B-3/REL-1/RT-11/RT-9 收官）
- 批次序 M1 net/M2 lobby/M3 media/M4 vision/M5 learn/M6 music/M7 book；七域精读审计+打磨轮全收官；server 审计 D38-D45（19 模块绿）。
- SEC 批（第 14 轮）收官：SEC-01 bc3b231（vision albumPhotos 非属主 403+缺失 404）/SEC-02+03 b011aa6（music Visible mapper 族）/SEC-04+06 5965d40（book 读隔离+进度前置+dedup 属主）；红绿证据齐；Maven 19 模块 BUILD SUCCESS。
- GTK 外观两批：8966f52（三主题四档+PreferencesWindow）；c8cd1c9（core profile/config 按 Profile 持久化+GTK/app 接线）。
- 阅读/语音批：RT-1 3e74402（epub/page/local 三模块）；RT-2 3193c4e（SAPI speech）；RT-3 2c5f7e5（reader 窗 UI）；RT-4 327df20（reader 桥+TTS 惰性构造 D-RT-19）；RT-5 b37966a（冒烟断言链+T-BOO-09）；RT-6 94b11d4（媒体键 LL 钩子）；RT-7 ae5fb90（learn 本地读口双属主过滤+四场景回归+T-LEARN-08）；RT-8 8f274b4（vision 契约口径收敛：SEC-01 修复后 D-VIS-03 diff→verified + 18 处 handler 行号漂移校正 + albums.rs 陈注释收敛 + JSON 同步，零服务端/零功能变更，8 文件）；RT-10（learn 学习页 UI：纯 UI 零 app 桥，ui 6 文件，workspace 927/927 + 冒烟学习段取证）。
- 视频分类批：C-0 4f5cb5e（缺口分析裁客户端优先两棒）；C-1 4ebe4e4（分类 UI 18 文件）；C-2 35429b9（批量删除+访问统计）。
- 布局批：L-1（用户实机插入指令：rail↔content 水平 Paned 拖拽调宽；theme 令牌 SIDEBAR_MIN 176/CONTENT_MIN 480；CSS 分栏分隔条+hover；冒烟布局四级下钻；reader font_scale_value() 钩子；P-RT-20 reader 字号运行期同步缺口立项——reader.rs 607 行「RT-4 起同步」为陈旧声明；GTK4 Paned 口径：min/max-position 只读派生无 setter、width-request 兼作最小宽、resize-start-child=首子级伸缩默认 TRUE）。
- B-3 收官（task #25，用户实机插入指令「服务端的配置地址不要藏那么深，直接在登录页，通过 mdns 自动发现，然后下拉选择即可」）：275b35e——net browse_mdns（MDNS_BROWSE_TIMEOUT=3s）+ ui login 服务端发现区（DropDown 行0占位+候选行/手动 Entry/连接+重新发现钮/反馈行，build 自动触发一次，header_session_text 单一事实源，测试 74→79）+ shell on_server_changed + app session discover_fn/select_fn（冒烟 400ms）；xtask R3 白名单 33→34 扩列 mdns-sd；net 65 lib/ui 79/冒烟 smoke-ok 全绿。
- REL-1 收官（用户插入指令「需要一键发版脚本，制品上传 gitee」）：c428f72（amend×2 保 755  exec bit）——scripts/release.sh 一键链（版本 bump+「新版>旧版」护栏+工作区/main/tag 冲撞检查+门禁+四处记录同步幂等+隔离冒烟+MSI/ZIP+gitee Release attach_files+删旧）+build_msi.sh（WiX 7 `wix build -arch x64 -out`；WIX0230 拆两组固定 GUID；cygpath -w）+packaging/hermitix.wxs.in+七要素交接（docs 81 篇/机器校验 107 卡）；dry-run×4+记录同步幂等已实证。
- RT-11 收官（task #24）：4f41dc9——接 6c0b89e 底座全链落地：learn 域 get_card_visible 双属主读口+cards::get 改签名、app/src/learn.rs 学习桥（BridgeShared+D-C-01 会话令牌共享+缓存优先读+显式失败）、UI bridge_enabled/shell Option 消费/launch 8 参 allow、冒烟 learn 特性分流（未登录→显式失败 hint→选中态保持 Some(d2)→smoke-ok）。全门禁绿（learn 110+4/app 5/ui 79/clippy 0/conflicts 11/xtask 32/check_docs 83 篇/audit_trace PASS/冒烟 smoke-ok）；Cargo.lock 未动。本轮踩坑：connect_map 巨闭包内嵌套断言/轮询闭包的三层克隆范式（L1 预克隆 own→L2 shadow→L3 只用局部；违者 E0507 FnOnce，tc2/tc3 最小复现存证）——详见 2026-12-02.md。
- RT-9 收官：56b8b24——music 本地读口属主隔离（D-MUS-01 同族，SEC-02/b011aa6 终裁后客户端残口收口；零服务端/零表变更只改查询）：db/tracks.rs 五读口+soft_delete 加 user_id=?、get_track 转写路径原语+新 get_track_visible；db/playlists.rs 新 get_playlist_visible、rename/set_shared/soft_delete 越权 0、add_track 改 INSERT..SELECT..WHERE EXISTS 歌单可见面（user_id=? OR shared=1 共建面）返 Option、list_tracks JOIN 属主/共建面（新常量 TRACK_JOIN_SELECT_COLS 消 id 列歧义）；域层经 current_user_id 取 user_id（未登录/不可见显式 Validation=fail-closed）、list_favorites 联查改 visible。三新隔离回归+冒烟隔离段；music 86 lib+4 smoke/clippy 0/conflicts 11/check_docs 84 篇 107 卡/audit_trace PASS；T-MUS-12 实现态回填+七要素交接。
- 踩坑存档：heredoc 写中文 memory 被单引号打断→用 Edit 追加；cut -c 按字节切 UTF-8 乱码→用 python 字符安全读；doc_lazy_continuation 续行须段落式；quick-xml 自闭合=Event::Empty 双形态；windows 0.58 flags 须 .0；SetWindowsHookExW 返 Result；verify 模式禁附 HERMITIX_SMOKE_EXPECT_SERVER；冒烟二进制须 --no-default-features --features media,vision,book,lobby[,learn] 重建；xtask 须 cd xtask 后 cargo run；巨闭包内嵌套闭包禁直接引用外层 captured 变量（预克隆/shadow 三层范式，违者 E0507）；glib 一次性 once 源（timeout_add_local_once）触发即自毁，槽存 SourceId 再 remove() 必 panic（glib 0.22 SourceId::remove 对失效 id result_from_gboolean unwrap）→ remove_pending_source 判活后移除（真机连续交互必现，冒烟同步段接入同步链首跑即复现）；`Option<Rc<T>>::as_ref()` 经 Rc AsRef<T> 解引用给出 `&T` 非 `&Rc<T>`，需传 `&Rc` 时写 `Some(&x)`；函数形参位禁 `///`（编译错）须 `//`；`Rc<RefCell<Option<Rc<dyn Fn(f32)>>>>>` 触发 clippy type_complexity → pub type alias 收编；INSERT..RETURNING 无行须 fetch_optional（Option<T>）；JOIN 同名列（id）须表别名前缀，改查询后清理无引用常量防 dead_code。
- git：实算以 `git rev-list --count HEAD` 为准；932 笔（1318b36=P1-4 读取体尺寸上限守卫、1b55f14=memory 回填、c80d00d=memory 回填、5a6f2bb=T-BOO-02 客户端半、ad63820=P-BOO-12、1c3af7a=P-RT-20、4620d1a=P-RT-20 memory 回填、f740ebf=P-BOO-12 memory 回填）；每棒收尾按需回填 memory 一笔，推送后以 rev-list 复核为准。

## 剩项/待裁
- RT-11 已收官（4f41dc9）；剩项归入既有清单：复习入口（SM-2 会话 UI）随后续批次；learn 真实 MySQL 端点级回归（阻塞真实环境）；UiMsg 通道/APP_ID/smoke 钩子终裁；W4+ rusqlite 重写批。
- REL-1 首跑真实发版：`GITEE_TOKEN=… scripts/release.sh --bump patch`（用户令牌随运行环境注入，禁入库；按发版零确认直跑）→ 复核 gitee Release/删旧/rollout-log 记录；AppInstaller 更新链/MSI 签名/size-gate 接入未做。
- SEC 批剩项：SEC-05（music 唯一索引/删除按行 P1）未修复；SEC-07（P2 能力缺失）判客户端本地回收站镜像兜底；SEC-01 同族 addAlbumPhoto 向他人相册/图库加照片可见性未裁（P2 观察）。D-VIS-03 已于 RT-8 销项（diff→verified）。
- P-RT-20 收官：reader 页字号档运行期同步销项——reader.rs `set_font_scale`（同值/非正/非有限保守不动 + apply_text_metrics + 防抖重排）+ `FontScaleSyncCell` 别名；shell.rs 壳层 sink 槽（设置页 on_changed 保存成败均推达、reader_page 构建后登记）；app.rs 冒烟断言链（登记态 Some、推达 1.5 → effective 30px、无效档不动）。同批修 reader.rs latent panic：once 源触发即自毁、槽存陈旧 id 再 remove 必 panic → `remove_pending_source`（MainContext::default().find_source_by_id 判活后移除，repaginate/hide 双槽同修）。ui 79 lib/冒烟 book 渠道 smoke-ok/clippy 0/conflicts 11/11/check_docs 85 篇 107 卡/audit_trace PASS；七要素交接 + T-BOO-09 运行态 bullet 销项。
- C-3 标签管理、C-4 上传审核：阻塞真实 MySQL 实测环境。契约缺口 P2：批量清空分类（域层已拦截）、分类移动/排序写入口、/api/media q 参数。
- 媒体收藏/取消转码/PIN 校验三契约缺口；addAlbumPhoto gallery 可见性（SEC-01 同族未裁）。
- P-BOO-12 收官：书籍域分页字符估算口径作废→em 宽度预算（page.rs `em_per_page` 容量恒等式 + `advance_em` 宽窄权重 1.0/0.5 + `hard_split_em` em 步进硬切；`chars_per_page`/0.85 混合系数删除；lib.rs/local.rs 口径与调用同步；锚定位/段接龙/UTF-8 边界语义保持；门面与 app 桥零改）。book 121 lib+4 smoke 全绿/冒烟 book smoke-ok/clippy 0/fmt 净；check_docs 86 篇；七要素交接（书籍域分页宽度预算.md）+ T-BOO-09 运行态 bullet。
- P1-4 收官（服务端 Java 读取体尺寸守卫，尺寸上限半边销项）：1318b36——server-api 新 `BodyReads`（单常量 MAX_RAW_BYTES=128MB 复用 D38 口径=Netty 聚合器同值；InputStream 分块倍增有界读超限即抛、Path 先查 Files.size 预检）+ `PayloadTooLargeException`（ApiException→宿主 413 信封）+ `ErrorCode.PAYLOAD_TOO_LARGE(413)`；`HttpResponseImpl.raw` 出口兜底（超限 413 信封 + oversized 旗标丢不对账 extraHeaders）；NettyHttpServer 聚合器字面量改引单常量；PluginClassLoader.readAll 委托。7 读点：lobby cover/StorageService.readRange/VisionEndpoints.originalPhoto（catch 重排先重抛）/WebResources×2+ConsoleResources+DocsEditorResources（classpath 有界读保 null 回落）/MediaEndpoints 全量代理两处 size 预检（新 MediaReply.payloadTooLarge=413 平铺信封）。Maven 19 模块 BUILD SUCCESS/624 测试 0 失败；红链（拆守卫：BodyReadsTest 红 2/7 + HttpResponseImplTest 红 3/6）复原复绿；check_docs 88 篇/audit_trace PASS；七要素交接（读取体尺寸上限守卫.md）。流式化半边挂起（D38：raw API 只收 byte[]）；客户端 error.rs 413/payload_too_large 归类同棒补齐。踩坑：仓内唯一 CRLF 文件 VisionEndpoints.java 被 Edit 工具归一 LF 会造假 2500 行 diff → checkout 复原+字节级 \r\n 拼接；暂存须 `git -c core.autocrlf=false add`；check_docs 文件间引用须仓内全相对路径；门禁 json 报告跑完归一回 LF。
- 阅读/语音：P-TTS-01 400ms 最短发声窗真机回归；presign TTL 客户端折减侧已销（T-BOO-02 半，服务端实证采样仍留 M1 mockito）；UiMsg 通道/APP_ID/smoke 钩子终裁；音量键实机回归；P-RT-20 真机回归（外观切 1.5 档→开书页 30px；外观页保存→阅读器链路端到端）；P-BOO-12 真机回归（真 EPUB：CJK/拉丁书页充满度目视 + 字号切档页数合理性）；T-BOO-02 真机弱网大书过期重取握手回归。
- W4+ rusqlite 重写批；music/book 端点级回归未上真实 MySQL；服务端 Java readAllBytes 全缓冲 P1 已销（P1-4 尺寸上限半边，1318b36）；Rust `upload.rs` 整读上传（P1-2）与 Java 流式化（P1-4 另半边）仍未清零。
- 合法待裁：Q1/Q2/Q9、EV 采购/时间戳、mDNS 终签（B-3 代码侧已完工 275b35e，待用户真机签收发现/选定闭环）。