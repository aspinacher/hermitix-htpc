# hermitix-htpc 项目长期记忆（fusion-refactor）

> 逐轮审计档案（D 编号/判据串/方法论）见 `.task-memory/fusion-refactor.md` 与 `.workbuddy/memory/2026-11-2x.md` 日志；本文件只留硬规则+架构裁决+进度基线。

## 硬规则（用户裁决，不得违反）
- 功能点为纲：方案驱动目标态契约；旧代码仅作①服务端契约事实证据②迁移追溯。
- 本地 SQLite 全缓存化（每 Profile=meta.db+8 域库）；服务端 MySQL+S3=唯一事实源；tokens.json(0600)/PIN/本地配置 carve-out。
- 目录名一律四字中文（docs/ 全树零例外）；五域词汇=视频/图片/音乐/书籍/游戏（crate 名仅代码层）。
- 幽灵完成防范：一切「完成」以 git show+工作区 ls/wc 双核验为准；成员写盘用 heredoc（单引号分隔符）+纯 ASCII 文件名+逐文件 wc 自验。
- 指认纪律：先按内容 grep 双核验再落盘。
- C 盘临时目录禁令：全域禁 std::env::temp_dir()/裸 tempfile::tempdir()，走 hermitix-core::tmp 政策目录；.cargo [env] 钉 TMPDIR/TEMP/TMP→D 盘 target/tmp；违规即 panic。
- 门禁：check_docs.py+audit_trace.py；xtask conflicts（11 条）；各 crate fmt/clippy/测试四门禁。
- s15 口径：md 数据行 split('|') 恰 13 段；server_ref 只收纯 `Xxx.java:数字-数字`；diff 行节标题须字面 `## 差异明细`。R-ref 门禁只校验 .md 引用；docs 间引用用仓内相对路径。

## 架构裁决要点
- 每 Profile SQLite 分域缓存；meta.db 唯一跨域存储、启动只开 meta.db 懒 ATTACH；token 不入库。
- 两步走：lobby/media/vision/learn/music/book 首发 sqlx 藏 trait，W4+ rusqlite 重写（B3 豁免六域含 book）。
- 契约基线=服务端实测 54 端点；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载；端口 47850。
- 渠道=编译期常量+运行期 experiments；MSI/AppInstaller 分发，便携 ZIP 被否、ZIP 仅备份。
- WS=tokio-tungstenite；音频互斥=后到者胜+降级共享+退出恢复无爆音；presign JSON 900s；media_mark push-only、unknown entity 永驻 pending；history=limit(50) 域内双轨。
- 跨域 DELETE 204 收口：net Host 信封无 2xx 空体分支（仅 parse_raw_envelope 有），204 空体落 `Internal("（HTTP 204）")`，各域 client delete_req 唯一回收 Ok(None)（music/book/vision/learn 均已对齐）；业务层零重复，防同文案多处漂移。

## 进度基线（2026-11-30）
- 批次序 M1 net/M2 lobby/M3 media/M4 vision/M5 learn/M6 music/M7 book。
- 各域逐文件精读审计收官测试数：net 93/lobby 123/core 10/media 138/vision 133/music 139/book 96+4 smoke。
- learn 打磨轮收官（20 文件全覆盖）：功能缺陷 1 项 D26 已修（开局笔 b762f20=client DELETE 204 唯一收口对齐三域+假注释订正+业务层去重+红态闭环）+7 处批量 upsert 占位列数注释订正（Python 脚本机校 17 个 *_ROW 全量比对）；105 lib+4 smoke 四门禁全绿。下一域候选：music（M6）。
- s15 契约门禁 2/2 PASS；learn/files/book 已入 s15 DOMAINS。
- git：gitee primary 可直推；HEAD 收官笔领先 gitee/main 1 笔（末次 push 18243c2）。
- 存储治理已交付（06-存储治理方案.md+清理工作空间.sh；节奏 T0 30.3G→T1 20.1G→T2 观察期后二次确认）。

## 剩项/待裁
- GTK app 层后置（ReadingProgressStore/SpeechOutput 真实现注入+翻页三种输入面+媒体键映射）；W4+ rusqlite 重写批。
- 契约缺口待裁：媒体收藏/取消转码/PIN 校验三件；reader 排版四旋钮 vs 05 §368 面板口径；cards/decks 本地读口无 user 过滤（D-BOO-01 共享库同族）。
- 合法待裁：Q1/Q2/Q9 家庭账号细节、EV 采购/时间戳、mDNS 终签。
- 内存治理剩项：P0 用户侧（.wslconfig 8G cap/Docker 限额/logs TTL 约 1.2G/WB 升级）；P1 仓内（ws 命令通道限界/vision 上传流式/Java readAllBytes 上限）。