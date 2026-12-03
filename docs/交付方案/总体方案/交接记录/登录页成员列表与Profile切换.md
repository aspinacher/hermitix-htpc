# 交接文档：登录页 Profile 成员列表与切换（Q1-a）

日期：2026-12-03｜批次：Q1-a｜状态：已收官（app 装配面完成，红链/门禁全绿）

## 1. 任务目标

落地 00 §B.1「Q1 终签=独立 Profile」的前端侧最小可验证面：登录页展示家庭成员列表（dad/kid/mom/grandpa ∪ 已建自定义 Profile），点击非当前成员切换到该 Profile。切换机制裁决为 **relaunch 先退后起**（02 §5.2 启动期单 Profile 装配，禁进程内热换）。

## 2. 完成范围

- `hermitix-core/src/profile.rs`：新增 `FAMILY_MEMBERS`（编译期家庭词汇）、`FamilyMember` 结构、`family_members(data_root)` 纯函数（词汇 ∪ profiles/ 目录扫描，同名去重、非法名/非目录剔除、升序）；模块 doc 补 Q1 段。
- `hermitix-ui/src/login.rs`：`MemberSwitchFn` 类型别名；`LoginContext` +3 字段（members/current_profile/on_switch）；成员卡 UI（账号卡上方，行三态文案：当前/已创建/未创建）+ 反馈 label；纯函数族 `member_label`/`current_member_feedback`/`switch_started_feedback`/`switch_disabled_feedback`。
- `app/src/switch.rs`（新文件）：`args_with_profile`（原参数除 `--profile` 族外全保留，末追加 `--profile=<name>`，后到者胜）+ `relaunch_with_profile`（current_exe 同步失败显式Err；`request_graceful_quit` 退场；2s 宽限线程 spawn 继任实例，失败仅 stderr——彼时旧实例已退无 UI 可反馈）；4 测试。
- `app/src/session.rs`：`LoginBridge` 持 `profile: Profile`（new 签名加参）；`login_context` 注入 members/current_profile/on_switch（生产接线=Some(relaunch_with_profile)）。窗口快照=启动期扫描，不热刷新（刷新由 relaunch 后新实例承载，禁进程内伪造活性）。
- `app/src/main.rs`：`mod switch;`（不加 headless cfg——session::login_context 全渠道编译引用本模块，头less 渠道无调用点零成本）；`LoginBridge::new(store.clone(), profile.clone())`；245 行（≤300 门禁合规）。
- 文档注记：02 §2.4 REG 行式落地说明（诚实最小落地=词汇∪目录扫描，持久化随 W4+ rusqlite）；05 §2.1 Q1 块补落地态注记（已终签+已实现/未实现清单）；项目交接.md §6.2「合法待裁」行校正（Q1/Q2/Q9 已终签，EV/mDNS 仍待用户）。

## 3. 关键改动与决策

- **切换机制=relaunch 而非进程内热换**：app 全部装配面（数据目录/连接池/会话桥）按启动期单 Profile 定型，热换=全量重建；relaunch 复用 P1-6 泄漏哨兵同范式（先退后起+2s 宽限+APP_ID 单实例语义）。差别仅在启动参数：本模块重算 `--profile`（后到者胜），泄漏重启原样继承。
- **成员列表=编译期词汇 ∪ 目录扫描**（零依赖纪律）：hermitix-core `[dependencies]` 为空，rusqlite 在 workspace Cargo.toml 注释（W4+ 激活）→ 不建 `profile_registry.db`（无真实消费者，禁幻觉消费面提前建库）；last_active_domain/kid 元信息待其生产消费者随行。
- **None=显式未启用反馈**范式沿袭（同 on_discover/on_select）：on_switch 为 None 时点击给「未启用」反馈，禁假切换。
- **成员卡点击闭包**预克隆 name/current/on_switch/members_feedback 后 move（E0507 范式：巨闭包内禁直捕外层 captured 变量）。

## 4. 验证方式及结果

- 红链（先红后绿口径）：core 3 新测（首装四行全未建/kid 已建+anna/zoe 追加/Bad Name 与 stray.txt 剔除+去重）、ui 2 新测（成员卡三态+切换反馈分支）、app switch 4 测（无参追加/分体+内联替换/重复坍缩/形似参数保留）——机制可证伪（探测非法目录剔除路径）。
- 全量门禁：fmt PASS；clippy workspace all-targets **0 告警**（修复 session.rs `FamilyMember` 未用 import）；`cargo test --workspace` **984 passed / 0 failed**；xtask conflicts 11/11 PASS；check_docs 97 篇 PASS；audit_trace PASS 0 问题。
- main.rs 245 行 ≤300 门禁值守。

## 5. 已知限制或风险

- 成员列表为启动期快照：运行期内新建 Profile 目录不热刷新（需 relaunch 后才可见）——诚实取舍，已在 login 模块 doc/本文件声明。
- `family_members` 的 `profiles/` 读取失败=空集（静默回落词汇），首装态误报风险仅影响展示不影响功能。
- 切换宽限 2s 内双击/快速多成员点击会叠加 spawn 多个继任实例（GTK 单实例语义下多余实例被吞激活退出，功能无害但 stderr 有噪声）——relaunch 是低频人工操作，记录不扩复杂度。

## 6. 未完成事项

- Q1 余项：last_active_domain 记录（域切换落盘时）；`profile_registry.db` 持久化（W4+ rusqlite 批，随真实消费者）。
- Q2：服务端 register 授权 guard（`lobby.admin` 开关）+ 登录页注册分支。
- Q9：`[parental]` core 配置段（四键+默认策略：总开关默认关/60min/日/周末 10:00-21:00）+ 设置页区块。
- 真机回归：relaunch 切换全链（旧实例退尽→继任起→配置/会话/目录隔离断言）；grandpa font_scale 预置链路目检。

## 7. 后续接手所需上下文

- 关键文件：`crates/hermitix-core/src/profile.rs`（family_members/FAMILY_MEMBERS）、`crates/hermitix-ui/src/login.rs`（成员卡+MemberSwitchFn）、`app/src/switch.rs`、`app/src/session.rs`（LoginBridge 持 profile）、`app/src/main.rs`（接线点）。
- 口径锚点：02 §5.2（启动期单 Profile）、02 §2.4（REG 落地态注记）、05 §2.1（Q1 落地态注记）、00 §B.1（Q1 终签）。
- 测试基线：core 44 / ui 81 / app 6 / workspace 984。
- MEMORY.md 长期记忆已含 Q1-a 条目；逐日日志 2026-12-04.md 记录本批次。