# fe-04 巨型 UI 文件拆分方法论（UI Splitting Method）

> 作者：颜可心（前端体验工程师，fusion-refactor 团队）
> 输入：arch-01 T1（UI 巨石=迁移最大成本项）、arch-04 §4.4（vision 第二、按 §2.6 样板目录拆、试金石）、代码结构.md §2.6（域标准骨架+域内分层铁律）、arch-06（测试分层：UI 以 headless 编译+导航冒烟为主）
> 实测对象：vision gui.rs **4700** / lobby main.rs **3114** / media gui.rs **2350**（arch-01 §1.1 实证）

---

## 1. 拆分总原则

1. **三层职责**（代码结构.md §2.6 铁律）：`types/api/<逻辑层>` 纯逻辑无 GTK 可单测；`ui/` 表现层只做事件转发与渲染；跨层只走 `async_channel<UiMsg>`（沿用 media 已验证线程模型，arch-01 §1.2-8）。
2. **一页一模块**：`domain/ui/<x>_page.rs` 对应 fe-01 一条路由；页内 >400 行=继续拆 widgets/。
3. **先立门禁再动手**：行数门禁 + 依赖图断言（xtask conflicts）先进 CI，后搬代码（arch-04 §4.3 顺序原则）。
4. **重构与功能变更分离**：拆分 PR 不含任何行为变更；视觉回归截图基线先行。
5. **同一模板、三种切割线画法**（主理人实测口径）：所有域共用同一目标目录模板（三层职责 + 一页一模块），但「切割线怎么画」由拆分性质决定——
   - **从零拆分（vision）**：gui.rs 4700 单文件、src 仅 9 文件（api_client 847/i18n 206/theme 182/heic_preview 143/main 113/cache 86/config 72/auth 48）、无任何页模块 → **从 fe-01 已定稿的 7 页职责倒推**：先列页面清单和每页职责，再把 build_ui（998-2736≈1740 行）/AppState（354-996）按「这段代码服务哪一页」归类；切不动的共享件才进 widgets/。倒推画法是本方法的试金石（arch-04 §4.4）。
   - **续拆 A（lobby）**：main.rs 3114，已拆 9 个页模块共 2677 行（detail 829/admin 809/db_actor 659/games 289/log 196/register 151/stats 144/sources 120/theme 100）→ **从剩余巨石的闭合边界顺推**：main.rs 的每个 build_ui 区段/open_* 对话函数都有明确页/对话落点，按现有模块名对齐搬迁（13 页映射见 §2.2），已有模块只做接口对齐（db_actor mpsc→UiMsg）不重写；crates/ 层本就模块化，不在拆分范围。
   - **续拆 B（media）**：gui.rs 2350，ui.rs + ui/library_page.rs（185 行）已起步 → **补齐式续拆**：只拆 gui.rs 中尚未成页的剩余页面（播放器页/转码/历史/下载）直接补进既有 ui/，player.rs/cli.rs/api_client.rs 等既有边界保持不动。
   - **复用口径（全文引用统一）**：桌面端实测 media 4493 + vision 6397 + lobby desktop 9588（lobby 全仓 12761 为含 crates 口径）；「复用 ~40%」失真，按 arch-01 §1.4 修正为**整体有效复用 20~25%**，且可机械搬运的低风险行集中在 theme/组件/页骨架——巨石内部恰恰是不可搬运部分（§4）。

---

## 2. 拆分对象：行数区间切割线（实测）

### 2.1 vision gui.rs（4700 行 → 目标 ~2000 UI + ~1400 逻辑 + ~300 存量）

| 现行区块（行数区间） | 职责 | 去向 |
|---|---|---|
| 1-34 头注释/导入/常量 PAGE_SIZE=300、ZOOM_STEP | 常量 | constants.rs + 各模块 |
| 37-46 Filter；49-81 Viewer；83-97 ViewerUi | 过滤条件/查看器状态/控件句柄 | types.rs（Filter/ViewerState 纯数据）；ui/viewer_page.rs（句柄） |
| 100-114 UiMsg；117-124 log_err/ExternalMsg | 跨层消息/错误留痕 | ui/msg.rs（域 UiMsg 定义集中）；log_err→core::log |
| 126-352 run/spawn_*（library/more/thumb/annotations） | 工作线程数据装载 | logic: timeline.rs + viewer.rs + ui/msg 路由 |
| 354-996 AppState（408-996 impl：open/close_viewer、zoom、rotate、navigate、reposition_boxes、refresh_anno_list、save_pending、delete_annotation、region_of、mark_keys、upload_files） | **查看器状态机 + 批注内核 + 上传**（最大不可机械搬运块，见 §4） | 逻辑层 viewer.rs（缩放/旋转/切换/区域坐标旋转）+ annotation.rs（乐观更新）+ upload 归 background.rs |
| 998-2736 build_ui（约 1740 行）：图库页 HeaderBar(1124)+侧栏 lists(1172-1229)+网格/列表(1229-1346)+查看器控件(1312-1395)+window(1395) | 全窗装配：时间线页 + 查看器页控件树 | ui/timeline_page.rs（侧栏/年度/网格/列表/批量栏）+ ui/viewer_page.rs（图+批注面板+沉浸） |
| 2736-3055 build_ui 尾部闭包（toggle_immersive 等） | 沉浸模式/快捷键接线 | ui/viewer_page.rs + shortcuts.rs（域快捷键表） |
| 3055-3107 CtxItem/ctx/show_ctx_menu | 右键菜单机制（通用） | ui/widgets/ctx_menu.rs（域内通用件） |
| 3107-3262 md_*/dot_markup/human_size/region_to(From)_rotated | markdown→pango、格式化、坐标旋转 | 逻辑层 viewer.rs/annotation.rs 纯函数（已有单测 mod md_tests 随之搬） |
| 3223-3460 cell_meta_markup/build_list_row/render_photos | 列表/网格行工厂 | ui/timeline_page.rs |
| 3460-3646 sel_*（选择模式全套 ~300 行） | 多选批量 | ui/widgets/selection.rs（时间线/查看器共用，域内件） |
| 3646-3750 spawn_photo_tags/rebuild_galleries_menu | 标签/图库菜单 | timeline_page + gallery 逻辑层 |
| 3750-3888 open_gallery_dialog/rebuild_target_menu | 图库对话框/移动目标菜单 | ui/widgets/dialogs.rs（域内通用对话框簇） |
| 3868-4192 photo_menu_items/attach_cell_menu | 照片右键菜单（~320 行） | ui/timeline_page.rs（菜单装配）+ 动作转 UiMsg 交逻辑层 |
| 4192-4525 open_album_dialog/build_category_row/category_menu_items/open_category_dialog/confirm_delete_category | 相册/分类 CRUD 对话 | ui/categories_page.rs + ui/widgets/dialogs.rs |
| 4525-4652 install_click_reload/drag_state_*/delete_tag_by_id/force_logout_to_login | 点击重载/拖拽状态/强制登出 | 逻辑层 timeline.rs；force_logout→DomainEvent::LogoutRequired |
| 4652-4700 md_tests | 已有单测 | 随纯函数入逻辑层 tests/ |

→ **slideshow_page 是纯新建**（现行 grep=0，VIS-16），ui/slideshow_page.rs + 逻辑层 slideshow/{mod,caption,presource}.rs，按流程W/界面交互 §2.4a 落。

### 2.2 lobby main.rs（3114 行）

| 现行区块（区间） | 职责 | 去向 |
|---|---|---|
| 1-98 main（含单实例锁 38-95） | 入口 | **app/src/main.rs** 统一（core::profile + TCP 锁，arch-03 ADR-001） |
| 99-149 run_bg/refresh_sources | 后台桥/来源标签刷新 | lobby/ui/sources_page.rs |
| 151-172 open_search | Ctrl+K 搜索窗 | **shell.search 公共页**（fe-01 §4.3），域结果经 COM-04 钩子 |
| 174-1076 open_conflict_center/open_profile_form/open_template_dialog/open_package_dialog/launch_* | 对话簇 + 启动器 | lobby/ui/{conflicts_page.rs,dialogs.rs} + 逻辑层 launch.rs（下载→校验→续启） |
| 1093-2179 build_ui 前半：NavigationView 栈(1124)、游戏库 lib_header(1264-1385)、games_search(1416)、window(1419) | 壳内游戏库页 | lobby/ui/library_page.rs + 壳 NavStack 化 |
| 1695-2179 build_ui 中：page_home(1695)/set_header(1719)/登录注册(2179) | 首页/设置/登录 | lobby/ui/home_page.rs；设置域 Section 化（COM-03）；登录归 shell.login |
| 2179-3086 build_ui 后半：page_emu(1285/2691)、Ctrl+K 接线(3015-3027)、sources 接线(3029-3074) | 模拟器页 + 快捷键 + 来源 | lobby/ui/emulators_page.rs + shortcuts.rs |

→ 已独立文件（admin_page 809/detail_page 829/games_page 289/stats_page 144/recent_page 63/register_page 151/sources_dialog 120/db_actor 659）**整文件平移**，其中 db_actor 的 mpsc→UiMsg 重接是既定改造项（arch-02 §2.4：lobby UI 消息机制重接）。

### 2.3 media gui.rs（2350 行，最薄）

build_ui(83-2078)→ shell 化（登录页/扫码/HeaderBar 摘除，归 shell.login + 域 HeaderBar）+ ui/library_page.rs 扩充；helpers(2083-2347 spawn_connect/refresh/categories/transcode/play+fetch_play_url)→ 逻辑层 api.rs/transcode.rs 门面。**轻拆**：media 已有 ui/ 抽取先例（library_page/player_page），风险最低，放最后。

---

## 3. 拆分 SOP（五步，可被 AI 代理单卡执行）

1. **画切割线**：按 §2 表逐段标注「行数区间 × 职责 × 去向文件」；一段只属一个页面/逻辑层，跨页共享件进 widgets/。
2. **抽共享件**：右键菜单（ctx_menu）、选择模式（selection）、对话框簇（dialogs）、渲染工具（cell_meta_markup/human_size）先抽成域内 widgets/，拆页时复用（ADR-006：仅 vision 用=留域内）。
3. **定消息契约**：域 UiMsg 集中到 ui/msg.rs（vision 现 100-114 已定型，媒体/lobby 对齐同一模式）；每变体注明「谁产出（工作线程）/谁消费（哪页）」。
4. **逐模块搬迁保编译**：一次一模块，`cargo check --features <域>` 必须绿才搬下一块；搬迁=移动不改写（T8 类既有缺陷单独开 issue，不夹带）。
5. **收尾**：mod.rs 声明、路径 import 修正、原巨石 `git rm`、更新 ROUTES/shortcuts 接线（routes.rs/shortcuts.rs 常量表）。

---

## 4. 不可机械搬运部分的处理原则

| 对象 | 为什么不能搬 | 原则 |
|---|---|---|
| vision AppState（Rc<RefCell> 巨型状态，被 ~200 处闭包捕获 `st.clone()`） | 搬迁即大规模重写闭包捕获面 | **按页面切分为页面级状态**（TimelineState/ViewerState/SlideshowState，仍 Rc<RefCell> 主线程持有）；跨页共享最低集走 `Rc<PageBus>`（域内事件总线，非跨 crate 通道，不违 ADR-005） |
| Viewer 内联状态机（zoom/rotate/navigate + 区域坐标旋转 region_to/from_rotated） | 与 GTK 控件坐标强耦合 | 逻辑层 viewer.rs 收**纯数据状态机**（ViewerState + 输入事件→输出变换），ui 层只套控件；region_to_rotated 等纯函数连 md_tests 一起搬后可单测 |
| 批注保存 save_pending/delete_annotation（乐观更新 + 失败回滚） | 时序逻辑埋在 UI 回调 | logic/annotation.rs 状态机化（pending→saving→saved/failed+rollback），UI 只转发 |
| lobby db_actor（std mpsc + DB 线程池，main.rs:105/2958/3054 + games_page.rs:79） | 机制不同栈 | 按 arch-02 §2.4：**域内机制合法**（不跨 crate），但 UI 侧收口为域 UiMsg：db_actor 结果 → UiMsg 变体 → 主线程渲染 |
| media/vision retext 注册表（语言切换重译控件，media gui.rs:95） | 每控件手工注册闭包 | 提升为域 ui 基类 `I18nLabel`（retext 自动注册）+ 公共方案见 fe-02 §5 |
| login 相关（三客户端各一套） | 归壳后接线面全变 | 不搬 UI，搬**能力**（pair 流程/auth 门面进 net::auth），UI 由 shell.login 重建 |

---

## 5. 拆分顺序与每步验证

**顺序：vision（试点）→ lobby → media**（arch-04 §4.4：vision 是「UI 拆分方法论试金石」，跑通后 lobby 复用；media 最薄且已有 ui/ 先例，风险最低放最后）。

| 步 | 动作 | 验证（不过不进下一步） |
|---|---|---|
| V0 | 切 vision timeline_page（含 widgets/ctx_menu、selection） | ①`cargo check --workspace --features vision` ②`--features headless` 编译（M0 出口形态）③导航冒烟：Alt+2 进 vision → 时间线渲染 →  Ctrl+F 搜索 → 方向键移动 → Enter 进查看器（脚本断言，fe-01 §11）④行数门禁 |
| V1 | 切 viewer_page + 逻辑层 viewer/annotation | 同上 + 批注保存/旋转/缩放冒烟 + md_tests 全绿 |
| V2 | 切 slideshow_page（新建 VIS-16） | 放映冒烟：开始→暂停→切换→停止（界面交互 §2.4a 快捷键表） |
| V3 | lobby main.rs→home/library/emulators/conflicts/dialogs + db_actor UiMsg 重接 | 导航冒烟：Alt+5→游戏库→搜索→详情→启动（核心缺失走冲突中心）+ 域切换压力 100 次零回归 |
| V4 | media gui.rs shell 化 + library/player 扩充 | 导航冒烟：Alt+1→媒体库→播放→Esc 返回 + 4K 播放/续播/转码对等清单（arch-04 闸 2） |
| V5 | 三域会师：full features + 首页聚合 + 全局搜索/通知 | fe-01 §3 全路由表遍历 + 域切换 100 次 + 视觉回归三主题截图 |

**行数门禁（进 xtask，与 conflicts 同脚本）**：app/src/main.rs ≤300（arch-02「>300 即重构信号」）；域 ui/*_page.rs ≤400；逻辑层单文件 ≤300；hermitix-ui 全 crate ≤2.0k（代码结构.md §1.1）；超线=PR 阻断。
**冒烟脚本落点**：xtask/smoke.rs（nav_smoke + 域切换压力），CI 与 arch-04 §4.5 双闸挂钩：闸 1=编译+门禁；闸 2=对等冒烟+视觉回归+该域旧仓冻结。

---

## 6. 风险控制

| 风险 | 对策 |
|---|---|
| 顺手改业务逻辑 | 拆分 PR 只允许「移动+最小接线」；diff 评审对照切割线表；行为变更必须另开卡 |
| 视觉回归无感知 | 每步拆完跑截图比对：Dark/Light/Ocean × 该域全部页面（组件库 §5 出厂检查单）；基线存 xtask/baseline/ |
| 拆到一半编译红 | 一次一模块 + 每模块 check 绿；红 >30min 即 revert 该模块 PR（主干始终可编译） |
| 巨石慢性反弹 | 行数门禁 CI 化 + PR 模板「新增 UI 文件≤400 行」勾选项 |
| Ai 代理卡片颗粒度 | 每卡=一切线段（区间/去向/验收命令三要素），对齐 pm-03「AI 任务闭环率 ≥70%」指标 |

## 7. 待确认

| # | 事项 | 建议 |
|---|---|---|
| F9 | PageBus（域内事件总线）是否需独立类型 | 用 Rc<RefCell<Vec<订阅>>> 极简实现，不引新 crate |
| F10 | 视觉回归截图在 headless 环境可行性（GTK 需要 display） | xvfb/Windows 虚拟桌面 or 逻辑层截图断言替代，W2 实测 |
| F11 | 行数门禁具体阈值是否按域差异化 | 首发统一 §5 阈值，vision 试点一周后复盘校准 |
