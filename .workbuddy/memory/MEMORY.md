# hermitix-htpc 项目长期记忆（fusion-refactor）

## 硬规则（用户裁决，2026-11-25~29，不得违反）
- 功能点为纲：方案以功能点设计驱动；旧代码仅作①服务端契约事实证据②迁移追溯参考，不驱动目标态契约判定。
- 本地存储仅缓存：SQLite 全缓存化（每 Profile = meta.db + 8 域库 media/vision/music/book/lobby/office/learn，files 规划中），服务端 MySQL+S3=唯一事实来源；tokens.json(0600)/PIN/本地配置 carve-out。
- 目录名一律四字中文（docs/ 全树零例外）；docs/交付方案/ = 8 分册 00~07 + 领域细分/；五域词汇=视频/图片/音乐/书籍/游戏（crate 名 media/vision/music/book/lobby 仅代码层）。
- 幽灵完成防范：一切「完成」以 git show + 工作区 ls/wc 双核验为准；成员（子代理）写盘用 Bash heredoc（单引号分隔符）+纯 ASCII 文件名+逐文件 wc 自验+回信 team-lead。
- 指认纪律：一切指认先按内容 grep 双核验再落盘。
- C 盘临时目录禁令（2026-11-29 用户硬规则）：全域禁 std::env::temp_dir()/裸 tempfile::tempdir()；临时文件走 hermitix-core::tmp 政策目录（解析序 HERMITIX_TMPDIR→exe 祖先中 target/tmp→相对 tmp，故意不含 OS temp，违规即 panic）；.cargo [env] 钉 TMPDIR/TEMP/TMP→D 盘 target/tmp；Java @TempDir 双侧工厂落 <user.dir>/target/tmp；xtask R8 门禁机校（conflicts 10→11 条）。
- 门禁：python docs/质量保证/check_docs.py + audit_trace.py；xtask conflicts；各 crate fmt/clippy/测试四门禁。
- S1.5 12 列口径坑：md 数据行 split('|') 恰 13 段；server_ref 只收纯 `Xxx.java:数字-数字`；diff/gap 行 md 节标题必须字面 `## 差异明细`。
- R-ref 门禁只校验 .md 引用；docs 间引用用仓内相对路径，file:/// 仅用于代码文件。

## 架构裁决要点
- 每 Profile SQLite 缓存分域；meta.db 唯一跨域存储、启动只开 meta.db 懒 ATTACH；token 不入库。
- 两步走：lobby/media/vision/learn/music/book 首发 sqlx 藏 trait，W4+ rusqlite 重写（B3 SQLX_EXEMPT_MEMBERS 六域含 book）。
- 契约基线=服务端实测 54 端点（04 卷降级参考稿）；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载；端口 47850（B-11）。
- 渠道=编译期常量（build.rs）+运行期 experiments 选 feed；MSI/AppInstaller 分发，便携 ZIP 被否、ZIP 仅备份。
- WS=tokio-tungstenite（async-std 删除）；音频互斥=05 §4.1「MED-18 后到者胜、降级共享+通知、退出恢复无爆音」；MUS-16=输出设备切换（Q3 裁剪仅 AudioExclusiveGuard 插桩）；BackgroundAudioSession 收敛 app 层（F12）。
- history=limit(默认 50) 域内双轨（D-MEDIA-04）；presign JSON 900s；media_mark push-only、unknown entity 拒收永驻 pending。

## 进度基线（2026-11-29）
- 代码批次序：M1 net / M2 lobby / M3 media / M4 vision / M5 learn / M6 music / M7 book。
- 已收官：M3 media（136 测试）、M4 vision（db+client+业务 127 测试）、M5 learn（104 测试）、M6 music 全批（db 17/client 43/业务 78 lib+4 smoke）、M7-a book.db（19 测试=15 lib+4 smoke）+M7-b book client（48 lib+4 smoke）+M7-c book 业务层（92 lib=15 db+33 client 存量+44 业务新 +4 smoke）。
- s15 契约门禁 2/2 PASS；learn/files/book 已入 s15 DOMAINS（book=书籍领域 min_rows 6/Host）。
- git：remote=gitee primary；2026-11-29 push 成功（1bb9ae8），B-13 外部权限阻塞已解除，本地提交可直推。
- 存储治理交付（1bb9ae8）：docs/交付方案/实施运维/06-存储治理方案.md（437 行）+ 根目录 清理工作空间.sh；实测工作空间 51G≈99% 可再生产物（旧项目 target 27.6G/当前 target 20G/旧 dist 2.4G/服务端产物/依赖缓存）；清理节奏 T0（30.3G）→T1（20.1G，M6-c 构建完成后）→T2 观察期后二次确认清除。
- 剩项：GTK app 层后置（ReadingProgressStore/SpeechOutput 真实现注入点+翻页三种输入面+媒体键映射）、W4+ rusqlite 重写批、媒体收藏/取消转码/PIN 校验三契约缺口待裁、reader 排版四旋钮与 05 §368 面板口径差异待产品终裁。
- M7-c 收官（8a9674f，2026-11-29）：book 业务层三模块 2834 行=library 1076（17 测试：滚动翻页/上传 409 兜底/作者分组/wants/items）/reader 1047（16 测试：presign 900s+300s 预刷窗/格式守卫 pdf+epub 闭集/进度 ReadingProgressStore 端口投影+双形态/bookmarks 全链/排版钳制/翻页派生）/tts 711（10 测试：BOO-14 播放非生成纯本地管线，分句双规则→FollowAlong 高亮状态机+媒体键段导航/SpeechOutput 端口+TtsConfig 旋钮/AudioExclusiveGuard 插桩同构镜像不自依赖）。方法论四条：①net 401 单飞刷新实证——RefreshFailed→Internal(规范文案) 是登录失效主通道、Unauthorized 仅为病态通道，落 SESSION_EXPIRED_MESSAGE+is_session_expired 判据；②断言与实现语义复盘两处（分句保留句末标点/非有限回落默认）；③R8 违规清零（library.rs #5 遗留裸 tempdir→tempdir_in(hermitix_core::tmp)，注释声称走政策目录但代码没有=注释与代码不一致典型）；④mockito query 第三例。git 机校：本地 151 笔（b2f4d36 后）/领先 gitee/main（tip c3862c3）2 笔。
- M7-c 打磨第二轮（1894de8，2026-11-29）：两轮通读审计修复七项缺陷并各配回归测试，94 lib+4 smoke 四门禁全绿——D1 属主隔离（edit/remove_bookmark+db soft_delete 双层 user_id 作用域）/D2 page_percent i128 防溢出/D3 tts 会话门控（Idle 媒体键 no-op，禁绕过 T 键起播）/D4 硬切块 trim/D5 is_want 空白拒收/D6 tombstone 编辑同拒（治「Ok 不生效」假象）/D7 save_progress percent 上行即钳读写同判据；另修 E0061 smoke 调用点 + hermitix-core 移 dev-dependencies（cargo unused_dependencies lint 默认 warn，仅 cfg(test) 消费=vision/lobby 先例）。方法论三条：net 401 单飞主通道判据复用；cargo 新 lint 实证搬运修法；「Ok 不生效」=本地累积表 tombstone 特有缺陷族、写口须与列表可见性同判据。非缺陷判定不改四项：LIKE 通配符不转义/滚动翻页无上限/browse_book 鉴权错回落本地（有本地行时）/bookmarks 按 book 读口无 user 过滤（D-BOO-01 共享库呈现兜底同族待裁）。
- M7-c 打磨第三轮（db223f3，2026-11-29 晚）：book 域第三轮审计补审剩余未审面+定向特征扫描（panic 面/id 校验覆盖/UTF-8 切片/算式正确性），修复 D8（set_error 补 `stage <> 'done'` 守卫：迟到错误回调不得把 done 终态打回 failed，与 set_stage CASE/complete_download downloading 同判据）+D9（turn_page saturating_sub/add+钳制防 i64::MIN/MAX 溢出 panic）；跨域同族扫描判非缺陷：vision_uploads 结构免疫（done 后硬删+顺序循环无迟到回调）、media_transcode 轮询镜像（MED-21 服务端为源）、music/learn/lobby 无同类状态机。94 lib+4 smoke 四门禁全绿，book 域三轮全覆盖收敛。git 机校：本地 155 笔/HEAD db223f3/领先 gitee/main（tip fb3fd87）1 笔。
- 跨域打磨轮（fe61ef1，2026-11-29 深夜）：book 收敛后把缺陷分类学（panic 面/算术与转换/属主作用域/状态机守卫/tombstone 可见性/读写同钳/输入校验覆盖）跨域同族扫描其余已收官域，命中修复 D10=vision client delete_req 缺 Host DELETE 204 无体兜底（/api/vision/* 全 Host 信封、net parse_host_envelope 无 2xx 空体分支（仅 Raw 有）、204 空体落 classify_status(204) 产生 Internal、6+ 删除路由成功即报错且零覆盖）→补 204 兜底+mockito 回归+注释订正；vision 128 lib+2 smoke 四门禁全绿。方法论：同族特征按「表类」分流判定（本地累积表=缺陷 vs 服务端权威镜像=不可达非缺陷，判据=写口是否经服务端授权链）。git 机校：本地 157 笔/HEAD fe61ef1/领先 gitee/main（tip 5479f91）1 笔。
- net 打磨轮（589d20e，2026-11-29）：hermitix-net 逐文件精读审计收官（src 8 文件 4235 行+4 测试文件 1994 行，风险优先序 download 1212→ws 612→client 632→capability 518→discovery 540→error 220→limiter 257→token_store 218→lib 30），命中修复 D11=ws.rs backoff_delay 抖动 (base/5)*nanos 走 Duration*u32（std checked_mul().expect），backoff_max_secs>92s 时 cap*1e9 越 Duration::MAX（约 1.8446e19ns）panic——退避是断线兜底路径、WsConfig 公开、配置不可假设默认 30s（此前「非缺陷」判定只演算默认 6e18ns 场景，越界失守）→ jitter_up_to u128 全程饱和运算+极端配置回归（base 越 92s 组合断言 [base, base+base/5]）；非缺陷：classify_code("unknown entity") 空格形态=服务端 200 rejects[] 前缀串口径实证（media is_unknown_entity_reject 同款）防御性映射保留，limiter/token_store/client/capability/discovery/download 全正确，三项设计债登记（submit 别名竞态不可达/chunk_bitmap 收敛一致性/tasks 终态永驻）。方法论：边界推演定位而非 grep（92s=base/5·1e9 vs Duration::MAX）；配置驱动 panic 面判据=公开 API 可达输入域。net 60 lib+33 集成+fmt+clippy 零告警，xtask 11-11。git 机校：本地 159 笔（b2f4d36 后）/HEAD 589d20e/领先 gitee/main（tip 7c33abe）1 笔。
- M7-b 收官（59cca0d，2026-11-29）：book client 层三文件 1645 行=mod 931/auth 350/discovery 364，33 新测试；动词面=learn 五动词+post_raw_query 上传链路（query title/author/format+raw octet-stream），禁 post_raw 裸形态/stream_get/put_presigned。方法论三条：①mockito path 匹配走 path_and_query() **含 query**，无 match_query 时带 query 请求不匹配→501→Internal("")（全域第三例，补 Matcher::Any）；②include_str 禁词自检针须拼接构造防自命中；③rustfmt chain_width 边界：域名 10 字符（book）比 11 字符（music）链长恰 60 被折单行。git 机校：本地 149 笔（b2f4d36 后）/领先 gitee/main（tip ac6a3cb）1 笔。
- 合法待裁（不阻塞开工）：Q1/Q2/Q9 家庭账号细节、EV 采购/时间戳、mDNS 产品终签。
- C 盘禁令+内存治理交付（2026-11-29 下午，本批提交）：docs/交付方案/实施运维/07-内存治理方案.md（12 章+3 附录）；C 盘禁令落地（tmp.rs 政策模块+13 文件 26 处+R8 门禁 11-11+Java 双侧工厂+服务端 workdir data/transcode 迁移）；clippy 1.100 存量 9 告警清零（is_multiple_of/push char/keys()/steam 死参数移除/discovery const 断言/profiles 带因豁免）。主机内存实测基线：31.8G 物理（可用 11.2G）/页文件 F: 96G/vmmem 9.4G 无 .wslconfig/WB 主会话 1950MB/孤儿 node×8≈490MB/~/.workbuddy 6.5G。剩项：P0 用户侧（.wslconfig 8G cap、Docker 限额、logs+traces TTL 清理约 1.2G、WB 升级），P1 仓内代码（ws 命令通道限界/vision 上传流式/Java readAllBytes 上限/无界缓存清零）。
