# CONTRIBUTING（本仓库工作流规范）

## 文档体系

| 目录 | 用途 | 更新时机 |
|---|---|---|
| docs/产品功能.md | 产品功能设计总表（对标矩阵+状态） | 需求变化时 |
| docs/技术架构.md | 技术选型与总体架构（v2.7） | 架构变化时 |
| docs/规格说明/*.md | 模块详细规格（API 契约/数据层/UI 行为；四字中文命名） | 动手写代码前必须先定稿 |
| docs/执行计划/*.md | 批次执行计划（checkbox 跟踪；四字中文命名） | 每批次开工时建，随做随勾 |
| docs/决策记录.md | 架构决策 ADR（不可逆/跨模块） | 影响架构时，按 docs/决策模板.md |
| docs/任务分解.md | WBS 最小可交付任务分解（E/T 编号） | 里程碑进入前细化 |
| CHANGELOG.md | 用户可见变更 | 每次发版 |

## 工作流（强制顺序）

1. **设计**：需求 → 更新 产品功能.md → 写/改对应 规格说明（含 API 契约与数据层）
2. **计划**：建 执行计划 文档，拆到可验证的最小步骤
3. **分支**：`git checkout -b feat/<topic>`（除琐碎修复外不用 main 直接改）
4. **实施**：服务端先行（契约），客户端跟进，测试同步写
5. **验证**：cargo test + mvn verify + e2e-smoke 全绿
6. **合并**：main 上 squash 提交，信息格式 `type(scope): summary`（feat/fix/docs/poc/test/build/ops）
7. **发版**：CHANGELOG → release.ps1 → tag → backup.ps1

## 脚本约定

- 所有 .ps1 必须 UTF-8 **带 BOM**（PS5.1 中文）或纯 ASCII；长命令一律落脚本文件，不做 shell 拼接
- Java 源文件必须无 BOM
- 版本常量由 release.ps1 自动同步（HealthController.VERSION）
## 踩坑经验清单（防重复犯错，持续追加）

| 类别 | 坑 | 正确做法 |
|---|---|---|
| 编码 | PS5.1 无 BOM 中文脚本按 GBK 解析 → 语法连环报错 | .ps1 要么 UTF-8 带 BOM，要么纯 ASCII（最终采用：纯 ASCII） |
| 编码 | `Set-Content -Encoding utf8` 写出带 BOM → javac 报非法字符 | Java 文件写入用 `[System.IO.File]::WriteAllText(path, text, [System.Text.UTF8Encoding]::new($false))` |
| 编码 | PowerShell Get-Content/Set-Content 读写 UTF-8 中文会乱码+吞换行 | 批量文本处理用 Node/读改写工具，不用 PS 字符串管道 |
| 编码 | `>` 重定向写 UTF-16 → read 工具判二进制 | 日志落盘统一 `Out-File -Encoding utf8` 或直接 node fs 写 |
| Java | 源文件带 BOM → javac 非法字符错误 | 任何 Java 写入路径都断言无 BOM |
| Java | MyBatis SqlSession.selectOne 不收裸 SQL+varargs | 用 Q 封装走 JDBC（保 MyBatis 事务语义） |
| Java | 中间件 catch(Exception) 吞掉路由 ResponseSignal → 全部 401 | next.run() 必须在 try 块外 |
| Java | MySQL tinyint(1) JDBC 映射 Boolean，`(Number)` 强转崩溃 | asDeleted 统一处理 Boolean/数字/字符串 |
| Rust | workspace 成员从根构建时 crate 级 .cargo/config.toml 不生效 | NDK linker 配置放仓库根 .cargo/config.toml |
| Rust | d8 对 javac 双重匿名类（$1$1）NPE | Android 壳 Java 代码全用命名内部类 |
| Android | API 34 镜像 zip 是 ZIP64，.NET 解压静默产出 0 字节 | 必须用 tar（libarchive）解压 |
| Android | 包名含下划线 → JNI 符号 _1 转义（Java_com_bb_1docs） | 生成 JNI 导出名时按规则转义 |
| Android | `adb install -r` 残留旧 .so → 符号变更看似无效 | 验证符号变更先 adb uninstall |
| Android | targetSdk 34 不隐式授 INTERNET 权限 | manifest 显式声明 |
| Android | Android 9+ 禁明文 HTTP | usesCleartextTraffic（正式版 HTTPS） |
| Windows | GTK 应用无 schemas → 无窗口按钮+GLib CRITICAL | 发行包带 gschemas.compiled + GSETTINGS_SCHEMA_DIR |
| Windows | exe 控制台子系统 → GUI+黑窗"双窗口" | #![windows_subsystem = "windows"] |
| Windows | 单实例锁强杀后残留 → 重启被静默拒绝 | 锁写 PID+存活检测+陈旧接管+弹窗提示 |
| 流程 | shell 拼接长命令反复出错 | 长命令一律落脚本文件（且先修编码） |
| 流程 | 版本常量不随发布更新 → 冒烟门禁抓漂移 | release.ps1 自动同步 HealthController.VERSION |
| Docker | Desktop 无提示退出（OOM）→ 容器 Exited 255 | scripts/env-heal.ps1 自愈：拉起 daemon+栈+healthz 等待 |
| Git | commit 消息含 -> 触发 shell 重定向 | 消息用 'a to b' 措辞，禁特殊符号 |
| 流程 | 前台裸跑长命令/交互式命令拖垮宿主 harness（DSH），整个会话现场丢失 | 运行前静态评审（交互？死循环？内存？），长命令落脚本+后台执行+超时+日志落盘；只允许命令自身退出并记录 exit code |
| PowerShell | `%VAR%` 是 cmd 语法，PS 字符串里不展开 → 字面量路径 `%SystemDrive%\...` 被创建并入 git | PS 用 `$env:VAR`；提交前 git status 复查陌生路径，禁盲目 `git add .` |
| Java | `Map.of` 不接受 null（NPE）→ 为绕开把错位字段兜底（email 填成 displayName） | 可空字段用 LinkedHashMap 逐字段组装，响应与 SPEC 契约表逐项核对 |
| Java | 受保护端点忘挂 auth 中间件（仅方法内自鉴权）→ 未认证 403/500 而非 401 | 路由注册统一挂 auth 中间件 + 方法内 requireAdmin 双层 |
| Rust/GTK | 持有 RefCell borrow_mut 期间调 store.append → items-changed 同步执行工厂 bind 回调再 borrow 同一格 → panic 跨 FFI 无法 unwind → abort(0xC0000409) | GTK 回调链里的 RefCell 等价无锁并发：先填数据再无锁改模型；回调读侧一律 try_borrow 降级；UI 单测无 main loop 覆盖不到，靠打包真实进程自检兜底 |
| 契约 | 错误状态码凭记忆写（validation()=422，SPEC 定 400） | 实现完成后对照 SPEC API 契约表逐行核对状态码/错误码 |
| SQL | 迁移文件一行两条语句 → 人工 ALTER 与审阅易漏 | V*.sql 一行一句；schema-init.sql 与 V 文件同步维护 |
| 文档 | 文档改名后旧引用未清零 → release.ps1 Test-Path 静默跳过，发行包 docs 缺失 | 改名后全库 grep 旧名至零匹配；打包复制对缺失文件 throw fail-loud |
| Windows | GUI 子系统进程 stderr fd 无效，GLib 日志或任何 eprintln 写 stderr 即 fatal abort（0xc0000409，两次实机崩溃根因） | main 最早处 log::init()：GLib log writer 换文件落盘（apps/desktop/src/log.rs）+ eprintln 清零 + panic hook 留证 |
| PowerShell | PS5.1 `Get-Content -Raw` 按 ANSI(GBK) 读无 BOM UTF-8 源文件再回写 → 中文注释乱码且吞换行，javac 报「需要标识符」（release 版本同步曾损坏 HealthController） | 脚本内读写一律 `[System.IO.File]::ReadAllText/WriteAllText` 显式 UTF-8；发版后必跑一次 mvn 编译冒烟 |
| Rust/GTK | `DropDown::new(model)` 的 model 参数是**按值** `impl IsA<ListModel>`，传 `Some(&string_list)` 报 E0277；`set_model` 才是按引用 | 构造用 `Some(list.clone())`；查 gtk4 crate auto 签名确认按值/按引用再传 |
| Rust/GTK | `connect_clicked(move)` 闭包内使用形参（db/win/widget）会**移动形参**，后续闭包/函数尾再用即 E0382/E0507 | 进闭包前统一 `let xxx_g = xxx.clone()`，闭包内用克隆；多闭包共用的控件各自预克隆 |
| 流程 | edit 工具 HASH 锚点=整行内容，跨行/多行批量替换若未完整带回原行，会误删闭合括号、类型行、标题行（当日 6+ 次小误伤） | 锚点替换串以原行内容为骨架；批量编辑后必须紧跟 cargo check 验证；不确定就先读再改 |
| Java | `String.valueOf(LinkedHashMap)` 产出 `{k=v}` 而非 JSON——Jackson 反序列化后的 payload 直写 JSON 列会被 MySQL 报 Invalid JSON（潜伏坑：参数曾不被使用） | payload 一律走 `Json.write(...)`；写 JSON 列的路径补冒烟
| 流程 | edit 替换后旧行/marker 残留（同一行被新行顶替但旧内容仍在，编译才暴露） | 批量 edit 后立刻核对 diff：无遗留 marker、无重复行，再 cargo check| Go/工具 | dist 版本比较用字符串字典序：0.1.9 会被排在新于 0.1.13，清理删最新版/启动旧版 | 版本一律语义比较（拆 x.y.z 数字逐段），见 tools/hermitctl util.go versionLess |
| 网络/环境 | 127.0.0.1:8082 可能被 WSL wslrelay 劫持指向旧版服务端（响应合法极难分辨） | 探活后用管理端点 401/404 判据甄别真容器；必要时回退 LAN IP |
