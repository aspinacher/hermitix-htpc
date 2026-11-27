# fe-02 组件体系与主题三源合并（DesignSystem & Theme）

> 作者：颜可心（前端体验工程师，fusion-refactor 团队）
> 输入：arch-05（GTK4 基座 + adw 仅系统明暗/设置窗 + media CSS 皮肤全域）、arch-03 ADR-006（组件第二个域需要才提升）、arch-04 S4（theme 三源合一 ~150 行，消灭 ~400 行重复）、docs 组件库.md v0.2、界面交互.md §9/§10
> 代码坐标：media/src/theme.rs(117 行) / lobby/apps/desktop/src/theme.rs(100 行) / vision/src/theme.rs(182 行) / lobby games_page.rs(GridStore+ListStore) / media ui/library_page.rs
> 落点：crates/hermitix-ui/src/{theme.rs, components/*, shell.rs}（代码结构.md §2.4）

---

## 1. 主题三源合并方案（399 行 → ~150 行）

### 1.1 三源实测对比

| 维度 | media theme.rs (117) | lobby theme.rs (100) | vision theme.rs (182) |
|---|---|---|---|
| Theme 枚举 | Dark/Light/Ocean + from_str/as_str/label(i18n)/next | 同构，但 label 硬编码中文 &'static str | 同构，label 走 i18n |
| Palette 字段 | 14 字段（bg/pane/card/hover/border/ink/ink2/ink3/accent_soft/accent_btn/input_bg/input_border/input_ink） | **与 media 逐字节相同**（注释「B5 拉齐口径」，arch-01 §1.2-1 实证） | 19 字段（+pane_bg/sel/accent/cell_bg/name_ink/count_ink/key_border） |
| CSS 生成 | format! 模板 ~50 行类 | @bg@ replace **仅 6 条基础类**（其余靠 adw 原生） | format! 模板 ~110 行类（.hv-*/.photo-card/.sel-badge/.tag-chip/.anno-box/.viewer-bar） |
| 明暗机制 | 纯 CSS Palette | **adw::StyleManager 强制明暗 + CSS 叠加** | 纯 CSS Palette |
| 持久化 | cache.rs KV pref("theme") | %APPDATA%/备份/旧项目-20261127/hermitix-lobby/theme.txt | config.json key |
| 已知缺陷 | apply_theme 对同一 provider 先 add+remove 再 add（结果对、语义乱，arch-01 T8） | 无 i18n label | 同 T8 |

### 1.2 合并后的 hermitix-ui::theme（单一事实源）

**职责切分（arch-05 裁决落地）**：
- **自绘 CSS Palette（全域统一）**：三套色板 + 全部应用级类 → `theme::css_for_theme()` 一个函数产出（字段取三源并集 19 字段，媒体/vision 独有字段下沉为组件变量而非顶层色板，见 1.3）。
- **adw 只做两件事**：①`adw::StyleManager::set_color_scheme` 跟随应用主题强制明暗（设置窗/adw 原生控件正确显色）②`adw::SettingsWindow` 承载设置中心。**除此之外组件一律 GTK4 基座 + 自绘 CSS**，不引 adw 组件（重写两个已上线界面 = 零收益全量回归，arch-05 主裁决表）。
- **持久化迁移**：theme.txt / cache KV / config.json 三处 → ConfigStore `appearance.theme`（迁移导入器 F5 读旧位置，arch-02 §2.6）；语言/字体缩放同路径。
- **热重载**：监听 ConfigStore watch(version)，改主题即时 apply，无重启（docs 组件库 §4 ThemeProvider）。

**apply_theme 语义修正（消除 T8）**：进程内缓存一个 `CssProvider`（once_cell），切换主题 = 旧 provider `remove_for_display` → `load_from_string(新 CSS)` → `add_for_display`，一次 remove 一次 add，顺序确定可单测。

### 1.3 合并后色板令牌表（以代码现状为准，docs 组件库 §1.1  drift 见 §7）

| 令牌 | Dark | Light | Ocean | 用途 |
|---|---|---|---|---|
| --color-bg | #0b1220 | #f6f8fb | #0d1b1e | 窗口底 |
| --color-pane | #0e1a33 | #eef3fa | #12262b | 侧栏/品牌面板 |
| --color-surface | #131d33 | #ffffff | #12262b | 卡片/面板 |
| --color-surface-hover | #1a2740 | #eef2f8 | #173339 | 悬停 |
| --color-sel | #16283f | #dbeafe | #1b4147 | 选中（vision 引入） |
| --color-border | #1e293b | #d7dee8 | #1e3a40 | 边框 |
| --color-ink / -ink2 / -ink3 | #ffffff/#e2e8f0/#c3cedd | #111827/#334155/#475569 | #ffffff/#d5eae6/#b0cfc9 | 三级文字 |
| --color-primary（accent_btn） | #0ea5e9 | #0284c7 | #14b8a6 | 强调/主按钮/选中 |
| --color-accent-soft | #7dd3fc | #0369a1 | #7ef0d4 | 点缀文字 |
| --color-input-bg / border / ink | #1a2740/#26334d/#e8eaf0 | #ffffff/#cbd5e1/#1a2233 | #173339/#254a51/#e2f0ee | 输入框 |
| --color-cell / --color-key | #1a2740/#26334d | #eef2f8/#cbd5e1 | #173339/#254a51 | 网格单元/键帽（vision 引入） |
| --color-anno | #ffd27d | #ffd27d | #ffd27d | 批注金（vision 域专用常量，不随主题变） |
| success/warning/error | #22c55e/#f59e0b/#ef4444（三主题同值） | | | 语义状态 |

> contrast 门槛：正文 4.5:1、大字/UI 3:1（WCAG AA，docs 组件库 §1.1）；vision 的 `.photo-anno`(#ffd27d on dark) 属大字/UI 档。
> **域专用 CSS 类不进 theme.rs**：.photo-card/.sel-badge/.tag-chip/.anno-*/.viewer-bar 留在 vision 域 ui/widgets（ADR-006 不回流），除非 lobby 游戏卡也要勾选徽标——按 §4 规则评审。

---

## 2. DesignSystem 组件清单（hermitix-ui::components）

> 分层：原子（Atoms）/分子（Molecules）/组织（Organisms）。全部组件出厂检查单见 docs 组件库 §5（快照/交互/a11y/三主题/边界/视觉回归）。

### 2.1 原子层

| 组件 | Rust 签名（骨架） | 状态 | 来源资产 |
|---|---|---|---|
| Button | `pub struct Button { variant: BtnVariant, size: BtnSize, loading: bool }`<br>`pub enum BtnVariant { Primary, Secondary, Outline, Ghost, Destructive }`<br>`pub enum BtnSize { Sm32, Md40, Lg48, Icon40 }` | Default/Hover/Active/Disabled/Loading；Loading 禁点转圈；Destructive 必过 Modal 二次确认 | media CSS .primary-btn/.destructive-action（gui.rs:295） |
| Label/Text | `Label` 薄封装 + ellipsize + 三档 ink | 超长省略、空值占位 | 三源通用 |
| Input/Entry | `Input { value: Option<String>, on_change }`；验证器 Required/Length/Pattern/Custom/Async | focus/disabled/error(inline) | media entry 样式 |
| Switch/Checkbox/Radio | 受控 `value+on_change` 双模 | — | docs 组件库 §2.7 |
| Badge/Chip/Avatar/Divider | `Badge::dot_or_pill(count)`、`Chip::tag(text, on_close)`、`Avatar::initial_fallback()` | — | docs §2.8；vision tag-chip |
| Skeleton | `Skeleton::new(w,h)` Pulse/Wave 两动画 1.5s | — | docs §1.2 |
| Spinner | `Spinner::new(size)` | — | — |

### 2.2 分子层

| 组件 | Rust 签名（骨架） | 状态/契约 | 来源资产 |
|---|---|---|---|
| **MediaCard**（五域通用） | `pub struct MediaCard<T> { item: T, layout: CardLayout, selectable: bool, selected: bool, playing: bool, progress: Option<f32>, badge: Option<String> }`<br>`pub enum CardLayout { Grid, List, Featured169, Compact48 }` | idle/hover/selected/playing/loading/error/**empty**（组件库 §2.2 MediaCardState）；单击选中、双击/Enter 激活、右键菜单、拖拽源/落点；键盘 Space 多选 + Shift 范围选 | media library_page 行（160x90 封面恒定 + 题 + meta）+ vision photo-card + lobby GameEntry 卡 |
| **VirtualList** | `pub struct VirtualList<T> { store: gio::ListStore, layout: ListGrid, overscan: usize=5, on_load_more }` | 键盘 ↑↓/Home/End/PageUp/Down + typeAhead；滚动 80% 触发 load_more；**性能契约 10 万项滚动 60fps、内存 <50MB** | lobby games_page.rs:59-73 GridView+ListView+store（现成原生虚拟化）+ media ListBox（无虚拟化，迁移时替换） |
| ProgressBar | `ProgressBar { value: f32, buffered: Option<f32>, chapters: Vec<f32>, interactive: bool }`<br>`on_seek: Option<Box<dyn Fn(f32)>>` | 播放/缓冲/下载三场景；interactive 拖拽 seek；变体 Default/Buffer/Ring；4/8/12px | media 转码轮询（gui.rs:38）+ 下载（CORE-03） |
| SearchBox | `SearchBox { placeholder, sections: Vec<SearchSection>, debounce_ms: 150 }` | Ctrl+K 唤起；分区最近5/各域Top3；↑↓Enter/Esc；命中高亮；**取消上一请求** | lobby open_search(main.rs:151) + media search_entry(gui.rs:319) |
| Toast | `Toast::show(level, msg, actions)`<br>`pub enum ToastLevel { Critical, Normal, Info }` | Critical 持久 + 动作；Normal 5s；Info 静默；专注模式接管（fe-03 §4） | 新建（三客户端均无） |
| Modal | `Modal { title, body: ModalBody::Confirm/Form/Pin, focus_trap: true }` | Esc/遮罩点击/焦点陷阱/200ms 开合动画；Pin 变体=数字键盘 + 遥控器友好大按钮 | media MessageDialog(gui.rs:2049) + lobby adw::Window 对话族 |
| EmptyState | `EmptyState { icon, title, subtitle, primary: Action, secondary: Option<Action> }` | 六场景文案表（界面交互 §7.2）；大按钮（遥控可点） | lobby games_page guide(68) |
| FileUpload | `FileUpload { accept, max_size, concurrent, on_progress }` | 白名单/大小/并发/进度 | docs §2.7 |

### 2.3 组织层（壳级）

| 组件 | 签名 | 职责 |
|---|---|---|
| **NavRail/Sidebar** | `Sidebar { active: DomainId, collapsed: bool, on_select, on_hover }` | 域导航 + 首页/最近/设置尾项；240↔64px 200ms；对齐 fe-01 §1 壳层 |
| HeaderBar | `HeaderBar { search_btn, notif_bell, account_menu, settings_btn }` | 壳层统一标题栏（域内导航 HeaderBar 由各域自备） |
| StatusBar | `StatusBar { task_chip, net_chip, version_chip }` | 后台任务/网络/版本（界面交互 §1.1 Footer） |
| Tabs | `Tabs { tabs, active, variant: Line/Enclosed/Soft/Pills }` | 域内多视图；←→/Home/End |

---

## 3. 设计令牌与字号阶梯

- **间距（4px 基网）**：xs4/sm8/md16/lg24/xl32/xxl48；布局 pageMargin24/toolbar48/sidebar240(折叠64)/header64/footer32（docs §1.2）。
- **圆角**：xs4/sm8/md12/lg16/xl24/full9999。**阴影**：xs~xl 五档 + focus 环 `0 0 0 2px var(--color-primary)`。
- **动画**：instant0/fast100/normal200/slow300/slower500；standard/spring/accelerate/decelerate 四缓动（界面交互 §6.1；微交互清单 15 条照用）。
- **字号阶梯 × font_scale**：caption11 / label13 / body15 / title18 / headline24 / display40 六档基值；`font_scale` 四旋钮预设 **0.9（紧凑）/1.0 /1.25（爷爷档，pm-03 T19）/1.5（强辅助）**——docs 组件库 §1.3 的范围 0.875~1.25 与 1.5 档冲突，取预设集合为准，范围标注【待确认 F8】。
- **font_scale 实现机制【待确认 F8】**：GTK4 无全局 font-scale API；候选 ①theme.rs 生成 CSS 时按 font_scale 乘法缩放全部字号（简单、无需改组件）②gtk Settings gtk-xft-dpi（影响第三方控件）。**建议 ①**，阅读器域内再叠一级独立缩放（BOO-12 四旋钮与全局 font_scale 叠加规则在 fe-03 定义）。
- 字族：sans=Noto Sans SC / serif=Noto Serif SC / mono=JetBrains Mono；RTL 预留（COM-09 i18n Could）。

---

## 4. ADR-006 组件提升规则（域 → 公共）

**判定标准（满足其一即提请提升）**：
1. **≥2 个域**出现同职责组件（如游戏卡勾选徽标 vs 照片卡勾选徽标）；
2. 组件无域业务语义，仅依赖 core 令牌 + UiMsg（如 VirtualList/ProgressBar/Toast）；
3. 安全/横切组件（FullscreenGuard/MSC 组件）天然公共。

**提升流程**：第二域需要 → 提 PR 到 hermitix-ui/components → 设计评审（令牌合规 + a11y 对比度 + 三主题截图）→ 迁移调用方 → 旧定义标 `#[deprecated]` 保留两个 MINOR（docs 组件库 §6）。
**禁止事项**：
- 域组件**禁止反向依赖** hermitix-ui 之外的域（xtask conflicts 断言，arch-06）；
- 域内专用件（批注工具条/歌词面板/游戏手柄映射面板）留 `domain/*/src/ui/widgets/`，**不回流**组件库，除非 втор 域需要；
- 禁止为单域需求给公共组件加 optional 特例参数（污染通用库）——特例放域内 subclass 或 CSS 类。

---

## 5. 主题与 i18n 集成

- **ThemeProvider**：apply_theme 注入全部令牌为 CSS 自定义属性（`--color-*`），组件/域 CSS 只准引用变量，**禁止硬编码颜色/字号/间距**（docs §4）。
- **I18nProvider**：采用**运行时表**（media/vision i18n.rs 实测为 HashMap+tr/trf，arch-01 §1.2-2）+ retext 注册表（media gui.rs:95「语言切换重译控件文本」）；docs 声称的「编译期键检查」落地为 **CI 脚本对账（键表 vs 源码 tr 调用集）**，不引 proc-macro（单人维护成本）。
- 语言/主题/字体缩放/follow_system 全部进 ConfigStore appearance 段，watch(version) 热重载。

---

## 6. 迁移影响与工作量

| 项 | 动作 | 行数变化 |
|---|---|---|
| theme 三源合一 | media+lobby+vision → theme.rs | 399 → ~150（净消 ~250）+ 组件/域 CSS 类下沉 |
| lobby theme.txt | ConfigStore 迁移导入器读旧值 | -100 持久化函数 |
| VirtualList | games_page 网格/列表工厂 + store → 通用件 | 抽取 ~120 行，media/vision 网格后续替换 |
| Modal | 三客户端 MessageDialog/adw::Window 对话族收敛 | 存量化节约 |
| Toast/NotificationCenter | 新建 | +~200 行（COM-05） |

---

## 7. 与 docs 的口径差异（需 PM 侧勘误）

1. docs 组件库 §1.1 色彩表三主题色值与**实测代码 Palette 不一致**（如 Ocean bg 文档 #082032 vs 代码 #0d1b1e；surface 文档 #0c2a46 vs 代码 #12262b）→ 以代码为准（arch-05「media CSS 皮肤全域」），文档表修订。
2. docs 组件库 §4「tr! 编译期键检查」与两套真实实现（运行时表）不符 → 按 CI 对账落地（arch-01 §1.2-2）。
3. font_scale 范围 0.875~1.25（docs）vs 四旋钮含 1.5（本方案）→ 待产品主人确认【F8】。
4. docs 组件库 §9「hermitix-ui/src/components.rs 单文件」与代码结构.md §2.4「components/ 每组件一文件」不一致 → 以后者为准。
