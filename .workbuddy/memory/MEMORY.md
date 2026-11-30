# hermitix-htpc 项目长期记忆（fusion-refactor）

> 逐轮审计档案（D 编号/判据串/方法论）见 `.task-memory/fusion-refactor.md` 与 `.workbuddy/memory/2026-11-2x.md`；本文件只留硬规则+架构裁决+进度基线。

## 硬规则（用户裁决，不得违反）
- 功能点为纲：方案驱动目标态契约；旧代码仅作①服务端契约事实证据②迁移追溯。
- 本地 SQLite 全缓存化（每 Profile=meta.db+8 域库）；服务端 MySQL+S3=唯一事实源；tokens.json(0600)/PIN/本地配置 carve-out。
- 目录名一律四字中文（docs/ 全树零例外）；五域词汇=视频/图片/音乐/书籍/游戏（crate 名仅代码层）。
- 幽灵完成防范：一切「完成」以 git show+工作区 ls/wc 双核验为准；成员写盘用 heredoc（单引号分隔符）+纯 ASCII 文件名+逐文件 wc 自验。
- 指认纪律：先按内容 grep 双核验再落盘。
- C 盘临时目录禁令：全域禁 std::env::temp_dir()/裸 tempfile::tempdir()，走 hermitix-core::tmp 政策目录；.cargo [env] 钉 TMPDIR/TEMP/TMP→workspace target/tmp（D36 起 relative=true 相对解析，换机自愈；只赋值不建目录）；违规即 panic。
- 门禁：check_docs.py+audit_trace.py；xtask conflicts（11 条）；各 crate fmt/clippy/测试四门禁。
- s15 口径：md 数据行 split('|') 恰 13 段；server_ref 只收纯 `Xxx.java:数字-数字`；diff 行节标题须字面 `## 差异明细`。R-ref 门禁只校验 .md 引用；docs 间引用用仓内相对路径。

## 架构裁决要点
- 每 Profile SQLite 分域缓存；meta.db 唯一跨域存储、启动只开 meta.db 懒 ATTACH；token 不入库。
- 两步走：lobby/media/vision/learn/music/book 首发 sqlx 藏 trait，W4+ rusqlite 重写（B3 豁免六域含 book）。
- 契约基线=服务端实测 54 端点；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载；端口 47850。
- 渠道=编译期常量+运行期 experiments；MSI/AppInstaller 分发，便携 ZIP 被否、ZIP 仅备份。
- WS=tokio-tungstenite；音频互斥=后到者胜+降级共享+退出恢复无爆音；presign JSON 900s；media_mark push-only、unknown entity 永驻 pending；history=limit(50) 域内双轨。
- 跨域 DELETE 收口（D31 修订）：net Host 信封任何 JSON 失败（含 204 空体）一律落 classify_status(status)，**Decode 只能来自传输层（状态码不可见、可发生于 5xx）**；四域（music/learn/book/vision）client 删 `Err(Decode)=>Ok(None)` 分支，`settle_delete` 唯一收口（Ok(Null)+`Internal("（HTTP 204）")`→Ok(None)，其余含 Decode 透传真错误）；media 为 Raw 信封（Decode 恒在 2xx 分支内）保留原分支。

## 进度基线（2026-11-30）
- 批次序 M1 net/M2 lobby/M3 media/M4 vision/M5 learn/M6 music/M7 book。
- 精读审计收官测试数：net 93/lobby 123/core 10/media 138/vision 133/learn 109/music 87/book 99（均含 smoke）。
- music 打磨轮收官（66e7cc4）：D27-D31（presign TTL/LRC/offset/outbox/DELETE 假成功收敛，settle_delete 收口+红态闭环）；media 注释补域别提示。至此七域收官。
- xtask/app 打磨轮收官（c385853 D32-D34+9237996 D35）：D32 app learn 特性漏接；D33 scanner ruleB 假红→禁令标记豁免+真树自证；D34 xtask 自测入 CI+选择标志归位；D35 R8 白名单按成员名收紧+注释行不判。xtask 32 测试绿；conflicts 11-11 维持。
- s15 契约门禁 2/2 PASS；learn/files/book 已入 s15 DOMAINS。
- scripts/CI 配置面审计轮收官（bd659a0 D36；23a5d64 D37 数字钉同族清除）：[env] 三变量绝对钉→relative=true（本机解析值探针实证不变）；DEFAULT_TOOLCHAIN 失实注记订正；ci.yml docs-gate 现状注订正；release.yml 补记 create-release/post-release-smoke 两 job 归 PKG-02/03；[alias] 补 test。全门禁绿。
- git：本地 186 笔/HEAD 21715a1（D39-D45）+回填笔/与 gitee 齐平。
- server 审计：D38 Netty 16MB→128MB；D39-D45 修中间件顺序、Lobby 快照/游标/game_tag 版本与归属、目录更新、Remember Me 原子轮换；19 模块 Maven 构建绿。H2 未覆盖 MySQL；读增版本与 Auth 其他多步写未宣称完成并发审计；readAllBytes=P1 债。
- 存储治理已交付（06-存储治理方案.md+清理工作空间.sh；节奏 T0→T1→T2 观察期后二次确认）。

## 剩项/待裁
- GTK app 层后置（阅读/语音真实现注入+翻页三种输入面+媒体键映射）；W4+ rusqlite 重写批。
- 契约缺口待裁：媒体收藏/取消转码/PIN 校验三件；reader 排版四旋钮 vs 05 面板口径；cards/decks 本地读口无 user 过滤（D-BOO-01 同族）。
- 合法待裁：Q1/Q2/Q9、EV 采购/时间戳、mDNS 终签。
- 内存治理剩项：P0 用户侧（.wslconfig 8G cap/Docker 限额/logs TTL/WB 升级）；P1 仓内（ws 命令通道限界/vision 上传流式）。