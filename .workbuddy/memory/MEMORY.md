# hermitix-htpc 项目长期记忆（fusion-refactor）

> 逐轮审计档案见 `.task-memory/fusion-refactor.md`；逐日日志见 `.workbuddy/memory/YYYY-MM-DD.md`（批次提交号/红链取证/踩坑明细在其中）。本文件只留硬规则+架构裁决+进度+剩项。

## 硬规则（用户裁决）
- 功能点为纲：方案驱动目标态契约；旧代码仅作服务端契约证据与迁移追溯。
- 每 Profile SQLite 分域缓存（meta.db+8 域库）；服务端 MySQL+S3=唯一事实源；tokens.json(0600)/PIN/本地配置 carve-out；token 不入库。
- 目录名一律四字中文；五域词汇=视频/图片/音乐/书籍/游戏（crate 名仅代码层）。
- 幽灵完成防范：「完成」以 git show+工作区 ls/wc 双核验为准；指认先 grep 双核验；每个可独立验证的最小任务完成后立即交七要素交接文档。
- C 盘临时目录禁令：全域禁 std::env::temp_dir()/裸 tempfile::tempdir()，走 hermitix-core::tmp；.cargo [env] 钉 TMPDIR→target/tmp；违规即 panic。
- 门禁：check_docs.py+audit_trace.py；xtask conflicts（11 条）；各 crate fmt/clippy/测试四门禁。
- s15 口径：md 数据行 split('|') 恰 13 段；server_ref 只收 `Xxx.java:数字-数字`；diff 行节标题须字面 `## 差异明细`；docs 间引用用仓内全相对路径。
- 用户级规则（跨项目，详见 user memory）：明确问题直修；方案决策先列选项+评分+推荐；反硬编码（护栏常量口径例外）；不兼容旧代码；发版零确认。

## 架构裁决要点
- 两步走：lobby/media/vision/learn/music/book 首发 sqlx 藏 trait，W4+ rusqlite 重写。契约基线=服务端实测 54 端点；mDNS=`_hermitix._tcp.local._`；net::download 全域唯一下载；端口 47850。
- 渠道=编译期常量+运行期 experiments；MSI/AppInstaller 分发，ZIP 仅备份。WS=tokio-tungstenite；音频互斥=后到者胜；presign JSON 900s；media_mark push-only；history=limit(50) 域内双轨。
- 跨域 DELETE 收口（D31）：net Host 信封 JSON 失败一律落 classify_status(status)；四域 client 删 Decode=>Ok(None) 分支、settle_delete 唯一收口；media 为 Raw 信封保留原分支。
- 属主隔离（SEC 批）：vision 相册非属主 403/缺失 404；music/book 契约无 403→「不可见=404」；music 可见性经 track.user_id EXISTS 派生；本地读口镜像同一口径（music 五读口+歌单共建面 user_id=? OR shared=1；book 进度前置校验+dedup 属主；learn 双属主过滤 RT-7）。
- 密钥/会话：session_handle()→AuthAdapter::tokens()→XxxClient::connect_with_tokens（D-C-01）；db::connect_file(&Path) 绕 URL 转义；cache/<domain>.db 落 <profile>/cache/。
- 泄漏哨兵（P1-6 收官 a12526d）：`[leak_sentinel]` 段可选启用（缺席静默/键不齐 warning/非法显式失败）；单实例 APP_ID 下重启=先退后起（graceful_quit→2s 直起 current_exe）；RSS 采样=psapi FFI/proc statm；斜率=最小二乘回归（非端点差）+ 冷却上升沿闸。

## 进度基线（2026-12-05，Q1 三批收官；P1 表全收官）
- 批次序 M1~M7 七域审计+打磨轮收官；server 审计 D38-D45 绿。已收官批次提交号与红链取证见 2026-12-02/03 日志。
- P1-6（a12526d）：core leak.rs 9 测试+config 段+ui graceful_quit+app 哨兵桥（2s 延迟）；红链三探针全先红后绿；workspace 973/0、conflicts 11/11、check_docs 95 篇、audit_trace 0、冒烟两段式 smoke-ok；七要素交接已交。
- P1-7：ws 命令通道队列长度埋点收官——net `cmd_queue_len/dropped_total` 原语（CMD_CHANNEL_CAP pub；累计丢帧与 CommandDropped 增量计数解耦）+ lobby `ws_queue_gauge_line` 接缝三判据（周期≈30s 对齐 07 §4.1/深度过半/丢帧即时）；范围裁决=不接 UI（SyncEngine::spawn 仅 tests/dual_device.rs 调用，零生产消费点→强行接 UI=死代码）；红链四探针、workspace 975/0、net lib 74、lobby lib 119、check_docs 97 篇；护栏常量口径（节律=引擎私有常量，不进配置，区别于 P1-6 有生产消费面）。
- Q1-a（登录页 Profile 成员列表）收官：core FAMILY_MEMBERS 词汇∪profiles/目录扫描（family_members，零依赖不建 registry 库）+ ui 成员卡三态+MemberSwitchFn + app switch.rs relaunch（先退后起/2s 宽限/--profile= 后到者胜，复刻 P1-6 范式）；LoginBridge 持 Profile 快照（禁进程内伪造活性快照）；core 44/ui 81/app 6、workspace 984/0、clippy 0、conflicts 11/11、docs 双门禁 PASS；七要素交接已交。
- Q2-a（注册授权服务端 guard）收官：register 从公开自注册改为授权双态（users 空表=引导匿名建首 admin；表非空需 admin Bearer 授权，401/403）；softGuard 中间件（无头匿名放行/带头必须有效）；**registration-open 开关删除**（不兼容旧代码）；授权判定置于重名检查前（禁枚举用户名）；auth 36 测+Maven 19 模块 640/0；红链三探针（授权门/序位/softGuard 静默）先红后绿；04 §148 契约行错误码改 401/403/409/429；七要素交接已交。客户端注册分支（Q2-b）未做。
- Q9-b（设置页家长控制区块）收官：ui `parental.rs` 新建（四旋钮 SwitchRow/三联 SpinRow 绑定 ParentalPrefs，读 parental_policy 生效口/写 save_parental_prefs；锁定态=入口摘要+PIN 行、解锁态=四键+保存/重锁、会话态不持久化；首进引导=终签默认摘要；validate_pin 4~6 位纯函数）+ parental_context 沿 run→launch→UiShell→SettingsPage 透传（9 参）；on_verify_pin 生产恒显式失败（B-17 服务端 argon2id 未接线，冒烟 seam HERMITIX_UI_SMOKE_PIN）；workspace 1003/0（parental 11 测）、conflicts 11/11、docs 102 篇、audit_trace 0/54；冒烟 parental 模式 smoke-ok + 隔离目录 [parental] 四键落盘实证 + 红链 explicit 晋升探针先红后绿；七要素交接已交。
- 真机反馈批次（799637c，2026-12-04 推送）收官：①侧栏三段式 IA（品牌行+分区导航+底部系统区，头部设置按钮移除）；②媒体分类新建改右键 Popover（new_root_button 全链清除）；③设置页「存储与媒体源」只读区（net platform_health GET /health 探测 + ui storage_status，登录自动探测；对象存储=服务端职责，客户端只做可见性）；④主窗口关闭显式退出收口（close-request→quit，修「进程存活窗口消失」僵滞）。main.rs R5 收口：三 helper 下沉新 app/src/settings.rs（309→223 行）。workspace 0 失败/clippy 0/conflicts 11/docs 102/audit_trace 0；三段冒烟全 smoke-ok。
- size-gate 接入（2026-12-04）：见剩项 REL-1 行（xtask 子命令 + PE 闭包装配 + release 接线 + 装机彩排闭环）。
- **Q1 余项收官（2026-12-05）**：域切换记录与壳层启动恢复——core `[shell] last_active_domain`（解析/保存/空串清除）+ ui `resolve_start_domain` 词汇收口（PAGES 前七项，未知名/系统页回落 home）+ shell navigate 落盘收口（失败 Warn 入日志面板）+ launch 接线 initial_domain/on_save_domain + verify 冒烟 HERMITIX_SMOKE_EXPECT_DOMAIN + 新冒烟模式 domain-fail。**环境修复（换机后置先决）**：工具链在场但 pwsh 默认 PATH 不含——git=D:\SoftWare\Git、Rust=D:\SoftWare\Rust（RUSTUP_HOME 同路径）、JDK=D:\SoftWare\jdk（系统运行时 25.0.5.1 LTS=JAVA_HOME）、python=D:\SoftWare\Python、mvn=D:\WorkSpace\apache-maven-3.9.9、MSYS2=D:\SoftWare\MSYS2；**MSYS2 缺 libadwaita 系统库**→pacman 装 mingw-w64-ucrt-x86_64-libadwaita 恢复 GTK 栈（libadwaita-sys 构建期 pkg-config 依赖）；CARGO_HOME registry cache 空→联网重取。workspace 1058/0、clippy 0、conflicts 11/11、xtask 40/40、check_docs 104 篇、冒烟三段红绿闭环（EXPECT_DOMAIN 红绿 + 未知名回落 home + domain-fail 红绿）；七要素交接《域切换记录与壳层启动恢复.md》已交。Q1 三批（成员列表/切换/域记录）到此全清。
- **hermitix-ui 审计开局（2026-12-05）**：最后未精读大面（16 文件 10861 行）通读+模式机扫，修复 D-UI-01=media_key.rs `MediaKeySession::start` 无登记握手（unmap Drop 早于线程 tid 注册→跳过 WM_QUIT→join 挂死消息泵）→ mpsc 登记握手，windows 门控回归真起真停+红态闭环（摘 recv+sleep 令竞态复现→测试挂起→复原复绿）。reader/login/parental/storage_status/theme/media/learn 判净；本批收官：16 文件 10861 行全覆盖（装配层 reader/media + preferences/server_settings/lib/error 判净），全域功能缺陷合计 2 项；D-UI-02=reader.rs 两处 ALL[index] 裸索引改 zip 截断（漂移降级不 panic）+ lib.rs run() doc 计数 9→12 订正。判非缺陷登记 4 类。workspace 1059/0 + 六门禁全绿 + 冒烟 smoke-ok；交接《ui逐文件审计收官与主题chip硬化.md》。**hermitix-ui 域裁决：审计循环收敛，下一候选=GTK app 层（app/src 九文件）**。
- **GTK app 层审计收官（2026-12-05）**：app/src 九文件 3080 行全覆盖（session/reader/media/learn/speech/settings/main/switch/leak），**全域零功能缺陷、零代码改动**（401 分流/开书握手/TTS generation 守卫/subtree_ids 环防御/SAPI MTA 三条件等既有防护复核确认）。**「逐项打磨」指令链 16 实体（net/lobby/core/media/vision/learn/music/book/xtask/app/scripts-CI/server/ui/app）全部逐文件审计收官**；剩项队列=size-gate standard/full 上限校准、W4+ rusqlite 重写批、AppInstaller 更新链/MSI 签名、Q9 COM-12、learn 真实 MySQL 回归、真机回归队列。
- **图片域首批 UI（2026-12-05）**：时间线只读网格+查看器（domain UI 第三例）——app vision 桥 337 行（offset 桥护/原图 full 下载/缩略图页批）+ ui vision 页 590 行（FlowBox+叠层+4 纯函数测）+ vision crate +46 行（connect_with_tokens/connect_file）；口径=短批终止 UI 侧/presign 不喂控件（B1 落盘→gdk 内容嗅探）/查看器禁假开图。workspace 1063/0 六门禁全绿+冒烟 smoke-ok；图片域管理批（相册/分类浏览+筛选，2026-12-05）已落地：ViewMode 三态+筛选横幅桥确认制+服务端直读筛选页；图片域上传入口已落地（FileDialog→run_upload 三态，2026-12-05）：v1 即时上传无队列；图片域删除+回收站已落地（2026-12-05，D-VIS-01 客户端镜像兜底，删除两步确认+还原降级文案+到期清理）；剩批量删除/还原选择集、相册增删、打标/移类、幻灯片、上传队列 UI、计数回写 DDL；音乐域首批 UI 已落地（2026-12-05，曲库检索+收藏；播放后端未接线=态行零请求，music 仅 full 渠道双门）；音乐域第二批（艺人/专辑 drill）已落地（2026-12-05）：MusicView 五态+面包屑+行点击下钻；下一批候选=歌单浏览+创建/加曲目，或播放后端立项，或游戏域 UI。

## 剩项/待裁
- P1-6 剩项：真机 4h soak 校准 `slope_limit_mib_per_hour`（07 §8：误重启 <1 次/周）；跨进程审计持久化（随 P2-2）；真机启用态回归。
- C-3 标签管理、C-4 上传审核：阻塞真实 MySQL。契约缺口 P2：批量清空分类/分类移动排序写入口//api/media q 参数；媒体收藏/取消转码/PIN 校验；addAlbumPhoto gallery 可见性（SEC-01 同族）。SEC-05 已裁决不改（D-MUS-03 覆盖：可重复入队+一次删全部行=服务端现状，禁反向加唯一索引；缺陷清单 2026-12-03 对账收敛）；SEC-07 判本地回收站镜像兜底（已裁）。
- W4+ rusqlite 重写批；learn 真实 MySQL 端点级回归；UiMsg 通道/APP_ID/smoke 钩子终裁；P1-7 余项=sync 引擎生产接线后埋点接 UI（引擎接线本身属独立功能点）+ 真机僵死 TCP 过载回归（P1-1 同条）。
- Q1 余项：`profile_registry.db` 持久化（W4+ rusqlite 批，随真实消费者）；last_active_domain 已收官（2026-12-05，见进度基线）；Q2=register 授权 guard+登录页注册分支已全链落地；Q9=`[parental]` 配置段+设置页家长控制区块已全链落地（core 四键/q9_policy/save 收口 + 设置页四旋钮+PIN 进入门槛状态机、首进引导；剩 COM-12 强制执行与 PIN 服务端校验、分级/允许的域两键）；真机 relaunch 切换全链回归。
- REL-1 已收官（v0.1.1=3d22599/bc44462，gitee Release id=1399779 三制品；脚本坑已修 0b99dc2）。剩项：AppInstaller 更新链/MSI 签名；v0.1.1 装机 72h panic/ERROR 盯哨复核。size-gate 接入 2026-12-04 收官：xtask size-gate 子命令（判据=装机+MSI 双上限/share 白名单/DLL 全枚举，数据源 scripts/packaging/size-gate.toml，JSONL 趋势 target/tmp/size-report.jsonl）+ release.sh B 构建后接线（--channel 域数推导）+ dll_closure.py PE 递归闭包替换 ldd 整目录探测（实测旧链捆 66 DLL/118MB、装机约 125MB 爆 PQ6 红线；新链 32 DLL/35.2MB、装机 42.2MB、MSI 13.07MB）+ zlib1.dll 补登（31+4 → 32+4=36）。实证：PATH=System32 冒烟 0、装机 33 文件/卸载 0 残留、xtask 40/40。**三渠道上限 2026-12-05 实测校准**（minimal 55/20、standard 60/23、full 60/23；实测 46.5/15.7、51.3/17.8、51.9/18.0，×1.15/×1.25 余量策略；DLL 清单按 MSYS2 闭包重录 61+4，D-PKG-01 修复 dll_closure 系统目录判据 105→61 DLL）；MSI 签名/AppInstaller 更新链仍待裁。
- 真机回归队列：P-TTS-01 400ms 窗、音量键、P-RT-20 字号链路、P-BOO-12 真 EPUB、T-BOO-02 弱网大书、mDNS 终签（B-3 待用户签收）。Q1/Q2/Q9 已于 2026-11-27 终签（默认假设即现行结论，终裁若翻改只动登录页/设置默认值）；EV 采购/时间戳仍待用户。

## 踩坑存档（高频致命）
- Maven：本机无 PATH mvn，用 `~/.m2/wrapper/dists/apache-maven-3.9.16/56ba1f9f/bin/mvn`；**JAVA_HOME 必须 graalvm-ce-25.0.2**（target 存量 class=Java25 编，JDK17 报 class version 69）；Windows python 不能直接 exec MSYS `/c/...` argv → mvn 由 bash 驱动、python 只做文件变异；ScopedValue.Carrier JDK25 取值=`call(Callable)`（run 仅 Runnable 版）；探针脚本崩在 subprocess 前会把变异遗留盘中且污染备份 → 崩后必检 git diff 复原再跑。
- 换行形态：Edit 工具在 Windows 会把 LF 文件写成 CRLF（git autocrlf=true 会再翻）→ 提交前 python 数 b'\r\n' 归一二进制 replace；门禁 json（机器校验/追溯审计）文本模式写翻 CRLF → 二进制归一回 LF 只留真 diff（total_docs 自增）。
- 红链口径：探针只改机制、不改被测试引用的常量（改 CAP 曾致测试循环假死）；测试 delta 单位须与实现口径一致（zigzag 写 ±512 字节相对 MiB 基线=空转假绿）。
- `cargo test | tail` 吞退出码 → 全量重定向再判 `$?`。bash heredoc 追加中文 memory 被单引号匹配打断 → Edit 追加。python 中文 argv 路径失败→os.listdir。**Edit 回执成功≠落位**（session.rs struct/impl 改造曾报成功实为未改）→ 关键 edit 后读文件复核；fmt gate 用 `cargo fmt --all -- --check` 出口码判（pipe tail 同样吞码）。
- **Git Bash 只转独立 argv 路径**：Windows python 吃 MSYS 风格 `/d/...` 必 WinError 3（嵌进 `python3 -c "…'$VAR'…"` 的路径不转；走 argv 才转）→ 发版脚本 MSI 体积计算曾因此毙链（0b99dc2 修）。本机无 `zip` 二进制→ZIP 兜底用 python stdlib zipfile。GTK 探测禁 xargs（env too large for exec）→bash 参数扩展。
- glib 一次性 once 源（timeout_add_local_once）触发即自毁，槽存 SourceId 再 remove() 必 panic → 判活后移除。巨闭包内嵌套闭包禁直接引用外层 captured 变量（预克隆/shadow 三层范式，违者 E0507）。
- CRLF 文件（VisionEndpoints.java）被 Edit 归一 LF 造假 diff → checkout 复原+字节级拼接；暂存须 `git -c core.autocrlf=false add`；门禁 json 跑完归一回 LF。
- `git status` 中文路径输出八进制转码（`\346\212\245…`），肉眼误读致 git pathspec 连续 does not exist → Glob 核真路径再比；TOML 注释禁 CJK 弯引号（U+201C/D），`key = 10 # 注释：…≈30s…` 被检出链判非法（P1-7 config.example 试探链新证）。
- 环境坑（2026-12-05 换机后置，全命中）：①pwsh 默认 PATH 无工具链（DSH 精简注入）→ 每条命令显式拼 PATH/ENV；②git dubious ownership（仓文件旧 SID）→ safe.directory 全局加；③Out-File `*>&1` 管道吞 $LASTEXITCODE（假红 101）→ 先 `$c = cmd *>&1` 再判码；④pwsh Out-File 默认 UTF-16LE 与 cargo UTF-8 输出混排 → 读 log 用 node toString('utf16le') 剥 NUL；⑤[IO.File]::ReadAllBytes 相对路径按 .NET 进程目录解析 ≠ PowerShell location → 字节级操作走 node；⑥MSYS2 完整性核验要含 libadwaita（gtk4 在场≠栈完整，libadwaita-sys 构建期才炸）。
- rustfmt/rustc 分歧：`>>>` in type alias；FFI 类型名须 CamelCase；psapi 链接须 `#[link(name="psapi")]`；gtk 用 `gtk4::prelude::*` 引 Cast；函数形参位禁 `///`（编译错）须 `//`；INSERT..RETURNING 无行须 fetch_optional；JOIN 同名列须表别名前缀。

## git
- git 实算以 `git rev-list --count HEAD` 为准；远端 gitee（GITEE_TOKEN 用户注入）。