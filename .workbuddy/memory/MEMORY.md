# hermitix-htpc 项目长期记忆（fusion-refactor）

> 逐轮审计档案（D 编号/判据串/方法论）见 `.task-memory/fusion-refactor.md`；逐日工作日志见 `.workbuddy/memory/YYYY-MM-DD.md`。本文件只留硬规则+架构裁决+进度基线与剩项，已收官批次明细不在此展开。

## 硬规则（用户裁决，不得违反）
- 功能点为纲：方案驱动目标态契约；旧代码仅作①服务端契约事实证据②迁移追溯。
- 本地 SQLite 全缓存化（每 Profile=meta.db+8 域库）；服务端 MySQL+S3=唯一事实源；tokens.json(0600)/PIN/本地配置 carve-out。
- 目录名一律四字中文（docs/ 全树零例外）；五域词汇=视频/图片/音乐/书籍/游戏（crate 名仅代码层）。
- 幽灵完成防范：一切「完成」以 git show+工作区 ls/wc 双核验为准；成员写盘用 heredoc（单引号分隔符）+纯 ASCII 文件名+逐文件 wc 自验。
- 指认纪律：先按内容 grep 双核验再落盘。交接纪律：每个可独立验证/交付的最小任务完成后立即交七要素交接文档；未达可交付状态不提前生成。
- C 盘临时目录禁令：全域禁 std::env::temp_dir()/裸 tempfile::tempdir()，走 hermitix-core::tmp；.cargo [env] 钉 TMPDIR/TEMP/TMP→workspace target/tmp（relative=true 换机自愈）；违规即 panic。
- 门禁：check_docs.py+audit_trace.py；xtask conflicts（11 条）；各 crate fmt/clippy/测试四门禁。
- s15 口径：md 数据行 split('|') 恰 13 段；server_ref 只收纯 `Xxx.java:数字-数字`；diff 行节标题须字面 `## 差异明细`。R-ref 门禁只校验 .md 引用；docs 间引用用仓内全相对路径。
- 用户级规则（跨项目，详见 user memory）：明确问题直修不要求复现；方案决策须先列选项+量化评分+推荐；反硬编码（护栏常量口径例外）；不兼容旧代码（删旧实现不留兼容层）；发版零确认。

## 架构裁决要点
- 每 Profile SQLite 分域缓存；meta.db 唯一跨域存储、启动只开 meta.db 懒 ATTACH；token 不入库。
- 两步走：lobby/media/vision/learn/music/book 首发 sqlx 藏 trait，W4+ rusqlite 重写。
- 契约基线=服务端实测 54 端点；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载；端口 47850。
- 渠道=编译期常量+运行期 experiments；MSI/AppInstaller 分发，便携 ZIP 被否、ZIP 仅备份。
- WS=tokio-tungstenite；音频互斥=后到者胜+降级共享+退出恢复无爆音；presign JSON 900s；media_mark push-only、unknown entity 永驻 pending；history=limit(50) 域内双轨。
- 跨域 DELETE 收口（D31）：net Host 信封 JSON 失败一律落 classify_status(status)；四域 client 删 Decode=>Ok(None) 分支、settle_delete 唯一收口；media 为 Raw 信封保留原分支。
- 属主隔离口径（SEC 批）：vision 相册非属主 403/缺失 404；music/book 契约无 403→统一「不可见=404」；music 可见性经 music_track.user_id EXISTS 派生；本地读口镜像同一口径（music 五读口+歌单共建面 user_id=? OR shared=1；book 进度读写前置可见性校验；learn cards/decks 双属主过滤 RT-7）。
- 密钥/会话：session_handle()→AuthAdapter::tokens()→XxxClient::connect_with_tokens（D-C-01/D-RT-12）；db::connect_file(&Path) 绕 URL 转义；cache/<domain>.db 落 <profile>/cache/。
- 泄漏哨兵（P1-6 收官 a12526d）：core 纯算法+`[leak_sentinel]` 配置段可选启用（段缺席静默不启动/键不齐 warning+不启动/非法值显式失败）；单实例 APP_ID 下重启=先退后起（`request_graceful_quit`→2s 延迟直起 current_exe）；RSS 采样=psapi FFI/proc statm；斜率=最小二乘回归非端点差（zigzag 抗噪）+ 冷却上升沿闸。

## 进度基线（2026-12-03，P1 表全收官：P1-1~P1-6 全清）
- 批次序 M1 net/M2 lobby/M3 media/M4 vision/M5 learn/M6 music/M7 book；七域精读审计+打磨轮全收官；server 审计 D38-D45（19 模块绿）。
- 已收官批次（提交号/明细见 2026-12-02/03 日志）：SEC 批；GTK 外观两批（8966f52/c8cd1c9）；阅读语音 RT-1~RT-11；视频分类 C-0~C-2（4f5cb5e/4ebe4e4/35429b9）；布局 L-1；B-3 mdns 登录（275b35e）；REL-1 一键发版（c428f72）；P-BOO-12 em 预算（ad63820）；P1-2 上传流式化；P1-4 读取体尺寸守卫（1318b36）；P1-5 无界缓存清零（5e43e1b）；P1-1 ws 命令通道有界化（e1837bd）。
- P1-6 收官（a12526d）：core leak.rs 算法 9 测试+config `[leak_sentinel]` 段+ui request_graceful_quit+app/src/leak.rs 哨兵桥（RESTART_SPAWN_DELAY=2s）；红链三探针（端点差/禁淘汰/冷却常开）全先红后绿；门禁全绿（workspace 973/0、conflicts 11/11、check_docs 95 篇、audit_trace 0、冒烟两段式）；七要素交接已交。剩项=真机 soak 校准斜率阈值 + 跨进程审计持久化（未做）。

## 剩项/待裁
- P1 表 2026-12-03 全收官（P1-1~P1-6 清零）。P1-6 剩项：真机 4h soak 校准 `slope_limit_mib_per_hour`（07 §8 判据：误重启 <1 次/周）；跨进程审计持久化（restarts 落 meta.db，随 P2-2）；真机启用态回归（冒烟不覆盖启用路径）。
- 泄漏哨兵（P1-6 收官 a12526d）：core 纯算法+`[leak_sentinel]` 配置段可选启用（段缺席静默不启动/键不齐 warning+不启动/非法值显式失败）；单实例 APP_ID 下重启=先退后起（`request_graceful_quit`→2s 延迟直起 current_exe）；RSS 采样=psapi FFI/proc statm。
- C-3 标签管理、C-4 上传审核：阻塞真实 MySQL 实测环境。契约缺口 P2：批量清空分类（域层已拦截）、分类移动/排序写入口、/api/media q 参数。媒体收藏/取消转码/PIN 校验三缺口；addAlbumPhoto gallery 可见性（SEC-01 同族 P2 观察）。
- SEC 批剩项：SEC-05（music 唯一索引/删除按行 P1）；SEC-07（P2）判客户端本地回收站镜像兜底。
- W4+ rusqlite 重写批；learn 真实 MySQL 端点级回归；UiMsg 通道/APP_ID/smoke 钩子终裁。
- REL-1 首跑真实发版：`GITEE_TOKEN=… scripts/release.sh --bump patch`（令牌随运行环境注入；发版零确认直跑）→ 复核 gitee Release/删旧/rollout-log；AppInstaller 更新链/MSI 签名/size-gate 未做。
- 真机回归队列：P-TTS-01 400ms 窗、音量键、P-RT-20 字号链路、P-BOO-12 真 EPUB、T-BOO-02 弱网大书、mDNS 终签（B-3 待用户签收）。
- 合法待裁：Q1/Q2/Q9、EV 采购/时间戳。

## 踩坑存档（高频致命项）
- 红链口径：探针只改机制、不改被测试引用的常量（曾改 CAP 为 usize::MAX 致测试循环假死）；测试 delta 单位须与实现口径一致（zigzag 写 ±512 字节相对 MiB 基线可忽略→假绿）。
- `cargo test | tail` 吞退出码 → 全量重定向日志再判 `$CARGO_EXIT`。
- glib 一次性 once 源（timeout_add_local_once）触发即自毁，槽存 SourceId 再 remove() 必 panic → remove_pending_source 判活后移除。
- 巨闭包内嵌套闭包禁直接引用外层 captured 变量（预克隆/shadow 三层范式，违者 E0507）。
- 仓内唯一 CRLF 文件被 Edit 工具归一 LF 会造假 diff → checkout 复原+字节级 \r\n 拼接；暂存 `git -c core.autocrlf=false add`；门禁 json 跑完归一回 LF。
- python 中文 argv 路径失败→os.listdir；bash cd 中文路径失败先核验真实目录名；cut -c 按字节切 UTF-8 乱码→python 字符安全读。
- rustfmt/rustc 分歧：`>>>` in type alias；FFI 类型名须 CamelCase（clippy non_camel_case）；psapi 链接须 `#[link(name="psapi")]`；gtk 用 `gtk4::prelude::*` 引 Cast；函数形参位禁 `///`（编译错）须 `//`。
- INSERT..RETURNING 无行须 fetch_optional；JOIN 同名列须表别名前缀；win 路径用 /c/... 形式。

## git
- 实算以 `git rev-list --count HEAD` 为准；远端名为 `gitee`（GITEE_TOKEN 由用户注入）；944 笔（a12526d=P1-6 泄漏哨兵原型、e1837bd=P1-1、5e43e1b=P1-5、b11ad8e=P1-3、8804a65=P1-2 book 半场、9fd228e=P1-2 vision、cec89ca/1318b36=P1-4、ad63820=P-BOO-12、1c3af7a=P-RT-20）；每棒收尾回填 memory 一笔，推送后 rev-list 复核。