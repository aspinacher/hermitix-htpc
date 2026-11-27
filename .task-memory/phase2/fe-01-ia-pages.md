# fe-01 信息架构与页面清单（前端体验 · IA & Pages）

> 作者：颜可心（前端体验工程师，fusion-refactor 团队）
> 输入：phase1 的 pm-01~04（功能点/分期/故事验收/边界与风险）、arch-01~08（诊断/目标态/ADR/迁移/选型/NFR/风险/契约基线）
> 代码坐标：备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/{gui.rs(2350 行),ui/library_page.rs,ui/player_page.rs,theme.rs}、备份/旧项目-20261127/hermitix-vision/client/desktop/pc-windows/src/gui.rs(4700 行)、备份/旧项目-20261127/hermitix-lobby/apps/desktop/src/{main.rs(3114 行),games_page.rs,detail_page.rs,stats_page.rs,admin_page.rs}
> 目标态落点：hermitix-ui/{shell.rs,router.rs,shortcut.rs,notification.rs,media_session.rs} + app/src/routes.rs（代码结构.md §2.4/§2.5）
> **数据口径（arch-08 §8.1）**：本文件的页面按「域功能点」组织；各页数据来源写「服务端契约域」而非具体 URL，接口路径/字段一律以服务端实测契约基线（contracts/*baseline + 插件路由源码 + W0 契约盘点表 S1.5）为准，**不得照抄 docs 接口契约 §2 的 54 端点表**（该表已裁决降级为参考稿）。

---

## 0. 结论速览（TL;DR）

1. **单壳五域**：进程内一个 UiShell（Header 64px / Sidebar 240px 折叠 64px / Content / StatusBar 32px，界面交互.md §1.1），域=侧边栏 Tab，同时仅一个活跃域（arch-02 §2.5 `DomainRegistry.active` 单实例）。
2. **路由两段式**：公共路由（login/home/search/settings/notifications/pin/about）由 app 注册；域路由由各域 `DomainLifecycle::routes()` 在域 init 时同步注册进 `hermitix-ui::router`（navstack），域 shutdown 时整体摘除——「路由随域走」是域懒加载的前端投影。
3. **页面总数（M0~M6 全量口径）**：公共 7 + media 6 + vision 7 + music 3 + book 3 + lobby 13 = **39 页**；其中 M2 首发（standard）覆盖公共 7 + media 6 + vision 7 + lobby 13，music/book 随 ADR-007 开关默认隐藏（beta 可见）。
4. **每页强制五态**：正常/空/加载/错误/无权限，缺一即不允许提 PR（本文 §10 给全局规范 + 各域三态矩阵）；空态必须可操作（承接 vision round 247「空态可操作化」经验）。
5. **入口降级链**：服务端能力位缺失（/api/discover capabilities）→ 隐藏入口 + 设置内可见的说明项，**不展示必然失败的页面**（arch-01 §1.5：music/book 不可默认服务端存在）。

---

## 1. 壳层信息架构（UiShell 三层 + 一 footer）

```
┌──────────────────────────────────────────────────────────────────────┐
│ HeaderBar 64px  [Logo hermitix] [🔍 搜索 Ctrl+K] [通知 🔔] [账号/家长] [设置 ⚙] │  ← 壳层所有，全域唯一
├───────────┬──────────────────────────────────────────────────────────┤
│ Sidebar   │  Content（NavStack：当前域页面栈）                        │
│ 240/64px  │  ┌────────────────────────────────────────────────────┐  │
│           │  │  域 HeaderBar（域内导航：视图切换/筛选/批量操作）   │  │
│ [🏠 首页] │  │────────────────────────────────────────────────────│  │
│ [🎬 视频] │  │                                                    │  │
│ [🖼 图片] │  │            页面主体（列表/网格/查看器/播放器）        │  │
│ [🎵 音乐] │  │                                                    │  │
│ [📚 书籍] │  └────────────────────────────────────────────────────┘  │
│ [🕹 游戏] │                                                          │
│ [📌 最近] │                                                          │
│ [⚙ 设置] │                                                          │
├───────────┴──────────────────────────────────────────────────────────┤
│ StatusBar 32px  [域切换防抖指示] [后台任务 扫描/下载/转码] [网络] [版本/更新] │  ← COM-05/COM-07/COM-15 出口
└──────────────────────────────────────────────────────────────────────┘
```

**与三旧客户端的差异即迁移成本项（fe-04 展开）**：
- media/vision 各自持有整窗 HeaderBar（media gui.rs:1419 区 HeaderBar、vision gui.rs:1124-1125）→ 迁入后**只保留域内导航 HeaderBar**，壳层 HeaderBar 由 UiShell 统一装配。
- lobby 已是 adw::NavigationView + NavigationPage 栈（lobby main.rs:1124、1695、2181-2187），是「壳内页栈」的最近样板 → hermitix-ui::NavStack 以其语义（push/pop + 标题）为原型，但基座回到 GTK4（arch-05 裁决：adw 仅系统明暗/设置窗）。
- media/vision/lobby 三客户端各有独立登录页（media gui.rs:100-166 B1 分栏登录、vision 831 行附近同款、lobby main.rs:2179 page_login）→ 统一后**登录归壳层公共页 /login**，域页面不再自带登录（COM-01 单入口）。

**响应式断点**（界面交互.md §1.2，客厅大屏 + 遥控场景生效）：XS<800 侧栏抽屉+底部 Tab；SM 800-1200 侧栏可折叠；MD 1200-1600 标准；LG 1600-2400 双列（列表+详情/预览）；XL>2400 三列。

---

## 2. 路由体系设计（router.rs）

### 2.1 Route 类型（核心定义，落地 hermitix-ui/src/router.rs）

```rust
/// 路由Id：壳层用于 push/pop/恢复，全局唯一（域前缀防撞车）
pub struct RouteId(pub &'static str);          // 例："media.library" / "shell.home"

pub enum RouteGuard {
    None,
    Login,                    // 未登录 → 重定向 /login（COM-01）
    Parental { feature: ParentalFeature },  // COM-12：kid 分级/时段校验 + PIN 延长
    Capability(&'static str), // 服务端 /api/discover capabilities 缺位 → 隐藏入口+降级页
    Experiment(&'static str), // ADR-007：config.experiments.music_enabled/book_enabled
}

pub enum PaneKind {
    List,        // 列表/网格页（VirtualList 承载）
    Detail,      // 详情页（媒体信息/游戏详情）
    Immersive,   // 沉浸页（播放器/查看器/放映/阅读器）→ FullscreenGuard 接管
    Dialog,      // 以模态窗口呈现（转码任务/冲突中心/账号表单）
    Pane,        // 设置类分页面（设置中心 Section 容器）
}

pub struct Route {
    pub id: RouteId,
    pub path: &'static str,        // 例："media/library"，仅诊断/埋点用，非 URL（桌面应用无地址栏）
    pub title_key: &'static str,   // i18n 键（core::i18n tr）
    pub domain: Option<DomainId>,  // None=公共路由（壳所有），Some=域路由
    pub guard: RouteGuard,
    pub pane: PaneKind,
}
```

### 2.2 公共路由 vs 域路由注册

| 分类 | 注册时机 | 注册者 | 内容 | 卸载 |
|---|---|---|---|---|
| 公共路由 | app 启动，UiShell::build 时一次性 | app/src/routes.rs `SHELL_ROUTES` | /login /home /search /settings /notifications /pin /about | 不卸载（壳生命周期=进程） |
| 域路由 | 域 init（同步壳阶段 <50ms，arch-02 §2.5） | 各域 `DomainLifecycle::routes() -> &'static [Route]` | 该域全部页面路由 | 域 shutdown 时整体摘除，NavStack 回落到 /home |

- app/src/routes.rs = `DOMAIN_ROUTES: &[(DomainId, &'static [Route])]` 常量汇总表（代码结构.md §2.5）；新增域只改此表 + 域 crate，不动壳。
- **域=编译期可选**：`--features media,vision` 的 minimal 渠道只编入对应域路由，sidebar 对应 Tab 不渲染（ADR-007 + features 裁剪，pm-02 §1）。

### 2.3 RouteGuard 三类守卫（路由即权限面）

| 守卫 | 拦截点 | 行为 | 出处 |
|---|---|---|---|
| Login | 任何需登录路由 | 未登录 push /login；登录成功后回跳原路由 | COM-01（pm-01） |
| Parental | 路由前 + 列表查询层 + 播放前 | kid Profile：分级过滤（域查询钩子）/时段到点弹窗锁定/PIN 延长 30min；拦截与误拦截均记日志（pm-03 家长控制命中指标） | COM-12（pm-04 §2 横切钩子） |
| Capability | 域 init 后首页渲染前 | capabilities 缺位 → 该功能入口置灰+tooltip「服务端未启用」，路由不可达；不渲染必然失败的页面 | arch-01 §1.5、pm-02 M4/M5 降级策略 |
| Experiment | sidebar 渲染时 | music/book 默认隐藏（beta 可见），设置→实验区可开 | ADR-007、arch-02 §2.2-10 |

### 2.4 NavStack 与每域恢复

- `NavStack::push(route)` / `pop()` / `replace()`；每域维护**独立页栈**，切域不销毁页栈（域实例常驻内存？——否：域实例 shutdown 即销毁，页栈只持久化「上次路由 id」，回域时重建栈并落到该路由）。**待确认**：域实例是否缓存（内存占用 vs 切换速度 500ms 预算），建议首发=不缓存，仅记 last_active_route（arch-02 §2.5「shutdown=abort_all+Drop」已隐含销毁）。
- 域切换预算 500ms（arch-02 §2.5）：防抖+旧域 shutdown+新域 init 同步壳+push(域默认路由)+本地缓存快照首渲染，网络数据经 UiMsg 异步回灌。**首屏渲染用的是缓存快照，不是网络等待**（media 冷缓存场景见 arch-06 待确认 #6）。
- 恢复点：`config.active_domain + config.<domain>.last_route` 落盘，重启回到原域原页（COM-13 kiosk 场景「开机即进首页」要求见 pm-03 客厅场景）。

---

## 3. 页面地图（全量）

| 页面 | 路由 | 职责 | 访问权限 | 来源用户故事/功能点 |
|---|---|---|---|---|
| 登录/配对 | shell.login | 账密登录 + 扫码配对 + 服务端自动发现（按钮） | 未登录 | 接入故事「3 次点击内进入首屏」/ COM-01/02 |
| 跨域首页 | shell.home | continue_items 混排卡片（继续观看/阅读/游玩）+ 快捷域入口 | 登录 | 首页故事 / COM-11（M2 出口必验项） |
| 全局搜索 | shell.search | Ctrl+K 唤出，分区结果（最近5/各域Top3），跳转域页 | 登录 | COM-04 |
| 设置中心 | shell.settings | COM-03 六大区块 + 各域 Section 工厂 + 实验区 | 登录（家长区块需 PIN） | COM-03/07/12；界面交互.md §3.4 |
| 通知中心 | shell.notifications | 三级通知列表、分组、专注模式 | 登录 | COM-05 |
| 家长 PIN 验证 | shell.pin | PIN 输入弹层（锁定延长/受限内容放行） | kid/PIN | COM-12 |
| 关于与更新 | shell.about | 版本/更新检查/日志导出/诊断报告 | 登录 | COM-07/08 |
| 媒体库 | media.library | 分类树 + 网格/列表 + 搜索过滤 + 批量操作 + 扫码入口 | 登录+分级过滤 | MED-01~04/06；media gui.rs:313-318 |
| 媒体详情 | media.detail | 元数据信息 + 收藏/标记 + 多版本/分集切换 + 章节/书签（v2 新增页，legacy 客户端无对应，PaneKind::Detail 的「媒体信息」载体） | 登录+分级过滤 | MED-05/06/15 |
| 播放器 | media.player | mpv 硬解播放 + OSD 控制栏 + 片头尾跳过 + 进度心跳 | 登录+Guard(GPU/Audio) | 视频故事/MED-11~14/25 |
| 转码任务 | media.transcode | 转码提交/轮询进度/取消 | 登录 | MED-23（档位归服务端，只读+跳转） |
| 观看历史 | media.history | 全量播放记录 + 继续观看 | 登录 | MED-24 |
| 离线下载 | media.downloads | 下载队列/进度/暂停恢复 | 登录 | MED-22（R9 出差离线包） |
| 时间线 | vision.timeline | 年份/图库/分类/标签侧栏 + 网格/列表/瀑布 + 多选批量 | 登录+分级过滤 | VIS-01/02/05/21；vision gui.rs:1124-1400 |
| 查看器 | vision.viewer | 缩放/旋转/批注/沉浸/信息面板 | 登录 | VIS-11/12/21/22 |
| 幻灯片放映 | vision.slideshow | VIS-16 沉浸放映 + 歌词式解说（新建） | 登录 | 图片故事/ VIS-16（M3 出口项） |
| 图库相册 | vision.albums | 图库/相册/智能分组浏览与管理 | 登录 | VIS-03/05/23/31 |
| 分类管理 | vision.categories | 分类树增删改 + 拖拽归类 | 登录 | VIS-21/32 |
| 回收站 | vision.trash | 30 天软删恢复/彻底删除 | 登录 | VIS-35（M3） |
| 上传队列 | vision.upload | 上传进度/重试/失败列表 | 登录 | VIS-36 |
| 曲库 | music.library | 曲目/艺人/专辑/播放列表/收藏 | 登录+Experiment | MUS-01/03/04/22（M4 beta） |
| 音乐播放器 | music.player | 迷你+全屏播放器/歌词逐行/设备切换 | 登录+Experiment+Guard(Audio) | 音乐故事/MUS-15/16 |
| 想读清单 | music.playlists | 播放列表/想听 | 登录+Experiment | MUS-03/25 |
| 书库 | book.library | 书架浏览 + 想读清单 + 元数据 | 登录+Experiment | BOO-01/02/24（M5 beta） |
| 阅读器 | book.reader | EPUB/CBZ 渲染 + 翻页 + 书签/笔记 + 排版四旋钮 | 登录+Experiment | 书籍故事/BOO-04/11/12/13 |
| 朗读 | book.tts | TTS 跟读（依赖本地/服务端能力位） | 登录+Experiment | BOO-14 |
| 游戏库首页 | lobby.home | 最近游玩/收藏/快捷入口 | 登录+分级过滤 | lobby main.rs:1695 page_home |
| 游戏库 | lobby.library | 网格/列表 + 搜索/排序/标签/来源筛选 + 空库引导 | 登录 | LOB-01/02；games_page.rs:25-73 |
| 游戏详情 | lobby.detail | 元数据/成就/时长/启动预设 | 登录 | LOB-11/12/22；detail_page.rs |
| 启动与运行 | lobby.launch | 启动加载遮罩 → 核心就绪检查 → 拉起 → 全屏 | 登录+Guard(GPU) | LOB-13/22/24；launch_item(main.rs:956) |
| 模拟器管理 | lobby.emulators | 核心/BIOS/环境安装与切换 | 登录 | LOB-24（R8 步2）；page_emu(main.rs:1285) |
| Steam 集成 | lobby.steam | Steam 库扫描 + steam:// 深链 | 登录 | LOB-05 拆分 Must 项 |
| 来源管理 | lobby.sources | 库来源增删 + 单源重扫 | 登录 | LOB-01；sources_dialog.rs |
| 冲突中心 | lobby.conflicts | 核心缺失一键下载/校验/自动续启 + 冲突清单 | 登录 | LOB-11/12/22；open_conflict_center(main.rs:174) |
| 云同步 | lobby.sync | outbox/pull/push 同步状态 + 手动触发 | 登录 | LOB-27（M2 Must） |
| 统计 | lobby.stats | 时长统计/视图主题 | 登录 | LOB-21 拆分 Should 项；stats_page.rs |
| 目录中心 | lobby.catalog | 插件/包目录浏览安装 | 登录 | LOB-25（M6，ADR-011 Package Registry） |
| 管理后台 | lobby.admin | 用户/角色/注册开关/PIN 重置 | 管理员 | LOB-26（多家庭用户管理必需） |
| 截图与录制 | lobby.screenshots | F12/F10 截图/录制管理 | 登录 | LOB-28（界面交互 §2.7 有规格无条目） |
| 登录/注册 | lobby.login | lobby 域登录态 + 首用户管理员注册 | 未登录 | LOB-26 注册开关（COM-01 规格缺口，pm-01 已标注） |

> 计数口径：39 页 = 公共 7 + media 6 + vision 7 + music 3 + book 3 + lobby 13。**lobby.login 是否为独立页待确认**：统一 COM-01 后理论上网关唯一，但 lobby 的「首用户=管理员+开关注册」语义（pm-01 COM-01 冲突）需要注册流程承接——建议并入 shell.login 的「注册」分支 + lobby.admin 的注册开关，**不设独立路由**。若裁决保留独立页，路由表 +1。

---
## 4. 公共域页面：关键页设计

### 4.1 跨域首页 shell.home（COM-11，M2 出口必验项）

布局骨架：
```
┌─────────────────────────────────────────────┐
│ HeaderBar（壳）                              │
├─────────────────────────────────────────────┤
│ 「继续」区（横向卡片轨）                        │
│ [🎬 续播·片名A 72%] [🖼 继续浏览·相册B] [🕹 续玩·游戏C] │
│ 「最近」区（按域分组的列表/网格）                │
│ 「全部域入口」区（5 域磁贴，Hidden 域不渲染）     │
├─────────────────────────────────────────────┤
│ StatusBar                                   │
└─────────────────────────────────────────────┘
```
核心交互：点击 continue 卡片 → 2s 内从上次进度 ±5s 起播/开读（交接点 5.5 + pm-03 验收）；域磁贴 = 域切换（500ms 防抖，fe-03 §2）。
五态：
- 正常：各域 continue_items 分段渲染；单域数据失败 → 该段显示「该域暂不可用 · 重试」，其余段正常（**局部失败不拖垮整页**）。
- 空：全新账号 → 「还没有开始观看/阅读」+ 引导磁贴（去媒体库/书库）。
- 加载：骨架卡片（.skeleton shimmer 1.5s，组件库.md §1.2）；<300ms 壳先行（arch-06），数据经 UiMsg 回灌。
- 错误：网络断 → 网络断开空态（「连接已断开 · 正在重连」+ [立即重试]）；401 → DomainEvent::LogoutRequired → 跳 shell.login。
- 无权限：kid 受限域卡片按 COM-12 过滤后不渲染；时段锁定 → 首页顶部出现锁定横幅 + [PIN 延长]。

### 4.2 登录/配对 shell.login（COM-01/02）

迁移来源：media gui.rs:100-166（B1 左右分栏：brand-pane 品牌 + form-pane 表单）+ discover_btn 自动发现（gui.rs:169-217）+ vision 同款分栏 + lobby 账密（main.rs:2179）。
布局：左 brand-pane（品牌/标语/特性）/ 右 form-pane（服务器地址 + [自动发现] / 用户名 / 密码 / [登录] / [扫码配对]）。扫码 = QR Picture 240x240（gui.rs:232-238 qr_pic）+ 三态 request_pair/bind_pair/poll_pair（media/src/auth.rs）。
五态：
- 正常：表单 + 缓存的历史服务器地址预填（cache::last_server）。
- 空：无历史地址 → 占位 `http://127.0.0.1:18080`（media gui.rs:137 原值保留为 placeholder）。
- 加载：发现中 status「正在发现服务端…」20s 超时（gui.rs:184 deadline）。
- 错误：登录失败 LoginFailed 红字（gui.rs:52 变体）；发现无果 → 「未发现服务端，请手动填写地址」；协议不兼容（COM-16 能力协商）→ 「服务端版本不兼容，请升级」+ 版本号。
- 无权限：注册关闭（lobby LOB-26 开关）→ 注册入口隐藏；403 → 「账号已被禁用，请联系管理员」（map_err 结构化错误映射，arch-01 §1.2-3）。

### 4.3 全局搜索 shell.search（COM-04）

布局：模态窗口（lobby open_search 原型 main.rs:151-172，520x400）→ 目标态升级为壳层 overlay：SearchEntry + 六分区（最近5 / 视频 / 图片 / 音乐 / 书籍 / 游戏各 Top3 + 查看全部）。
交互：Ctrl+K 唤起（已有 lobby 实现 main.rs:3015-3027 可整体迁移）；150ms 防抖 + 取消上一请求（组件库.md §2.4）；↑↓/Enter/Esc；命中高亮。
五态：正常=分区结果；空=「未找到 · 尝试简化关键词」+ [清空搜索]（界面交互 §7.2）；加载=行内骨架；错误=分区级「该域搜索失败」；无权限=kid 域结果按 COM-12 过滤后该分区不显示。

### 4.4 设置中心 shell.settings（COM-03）

布局：adw SettingsWindow（arch-05 裁决：adw 仅系统明暗/设置窗）+ 左导航右内容；六大区块=账号/存储/网络/外观/家长控制/关于 + **各域 Section 工厂**（签名带域 Config，界面交互 §3.4）+ **实验区**（ADR-007）。
交互：修改即写 ConfigStore + watch(version) 广播热重载（外观类无需重启）；家长控制区块需 PIN 进入；存储区块的「媒体库路径管理」= 只读 + 跳转服务端 web-console（T17 裁决，pm-01 COM-03）。
五态：正常；空=新区块无内容时显示「该域未启用」而非空白；加载=设置页整体同步渲染（本地配置无网络依赖）；错误=保存失败 inline 重试；无权限=kid Profile 锁外观/家长区块（PIN 可开）。

### 4.5 通知中心 shell.notifications（COM-05）

交互规格见 fe-03 §4（三级通知/分组/专注模式）。入口=HeaderBar 铃铛 + StatusBar 红点。五态：正常=列表分组（今天/昨天/更早，maxPerGroup 10）；空=「暂无通知」；加载=首开拉取历史通知；错误=「通知加载失败 · 重试」；无权限= kid 只看自己的会话通知。

---

## 5. media 域页面与三态矩阵

| 页面 | 加载态 | 空态 | 错误态 | 无权限态 |
|---|---|---|---|---|
| media.library 媒体库 | 首载 Skeleton 行（封面 160x90 恒定占位，library_page.rs:59-71）；翻页底部 Spinner；刷新静默 | 「暂无视频」+ [扫描媒体库]（服务端扫）+ [手动添加]；分类为空 → 「该分类下暂无内容 · [浏览全部]」 | 列表请求失败 → page 级「加载失败 · [重试]」（保留上次成功数据）；单行封面失败 → 行内叹号 | kid：分级过滤后列表直接不含该内容；越权直达（深链）→ 拦截页「访问受限 · [切换账号]」 |
| media.player 播放器 | 缓冲指示器（mpv 起播前）；取播放地址中转圈 | 队列空 → 不可进入（入口置灰） | 播放失败 → 「无法播放此视频 · [重试][切换画质][报告问题]」（界面交互 §7.2）；4K 抢显存失败 → **降级软解 + Toast 提示**（arch-02 §2.3，禁 panic） | kid 时段到点 → 播放中弹窗锁定（暂停播放 + PIN 延长 30min） |
| media.transcode 转码 | 进度条轮询中（POLL_LIMIT 150 次×2s，gui.rs:37） | 「暂无转码任务」+ [发起转码] | 轮询失败 → 任务行错误标记 + [重试]；档位接口 403 → 「转码档位由服务端管理 · [打开 web-console]」 | 档位只读（T17：归服务端），无写权限态 |
| media.history 历史 | 骨架 | 「还没有观看记录」 | 加载失败 → 重试 | kid 只看自己历史 |
| media.downloads 下载 | 队列进度条 | 「暂无下载任务」 | 失败项 [重试]；磁盘不足 → critical 通知 + 暂停全部 | kid：下载需 PIN（流量/存储管控）【待确认：是否列入 M3】 |

media 域首版对齐的旧行为（迁移对等冒烟，arch-04 §4.5 闸 2）：4K 播放/续播/转码；关闭守卫询问（media gui.rs:2044-2076：mpv 播放中关闭窗口 → 确认对话框，新壳保留为「域切换/退出」时的统一数据保护）。

---

## 6. vision 域页面与三态矩阵

| 页面 | 加载态 | 空态 | 错误态 | 无权限态 |
|---|---|---|---|---|
| vision.timeline 时间线 | 首屏 Skeleton 网格；翻页 PAGE_SIZE=300（gui.rs:33）底部 Spinner；缩略图 LQIP 渐显 300ms | 「图库为空」+ [上传照片]（拖拽区）/ [扫描相册]；筛选无结果 → 空态 + [清除筛选] | 请求失败 → **区分会话过期与网络错误**（gui.rs:142-168：`__SESSION_EXPIRED__` 触发强制登出，普通错误 inline 重试）——轮 240 修正必须保留 | kid：人脸/人物标签过滤 |
| vision.viewer 查看器 | 原图加载中转圈 + 相邻 2 张预加载（界面交互 §2.4） | （查看器不适用空态：由时间线入口置灰） | 加载失败 → 「图片加载失败 · [重试]」+ 保留缩略图 | 受限相册 → 拦截页 |
| vision.slideshow 放映 | 首图 <2s 出图淡入 300ms；新图预加载 | 空范围 → 入口置灰 + tooltip「当前无可放映内容」 | 断连 5 次 → 自动暂停 + Toast「网络异常, 已暂停」（pm-03 验收）；单图失败跳过且计数仍含 | 受限相册不可放映 |
| vision.albums 图库 | 骨架 | 「暂无图库」+ [新建图库] | 失败重试 | 家庭图库 kid 可见性 |
| vision.categories 分类 | 同步渲染 | 「暂无分类」 | 删除确认对话框（confirm_delete_category） | — |
| vision.trash 回收站 | 骨架 | 「回收站为空 · 30 天自动清理」 | 还原失败 inline | — |
| vision.upload 上传 | 队列进度 | 「暂无上传任务」 | 失败项 [重试]；断点续传 | kid 上传需 PIN【待确认】 |

> VIS-16 放映页是 M3 差异化核心（COM-14 屏保复用其引擎），当前 vision 客户端**尚无 slideshow 实现**（gui.rs 内无 slideshow/caption 代码，实测 grep=0）→ 属**新建**而非迁移，接口按客户端兜底口径读 photo 的 description/annotations（pm-01 VIS-16 S1 结论）。

---

## 7. music 域页面与三态矩阵（M4 beta，ADR-007 默认隐藏）

| 页面 | 加载态 | 空态 | 错误态 | 无权限态 |
|---|---|---|---|---|
| music.library 曲库 | Skeleton + 扫描进度（服务端 scan 端点，pm-01 MUS-01 契约基线化） | 「曲库为空 · 去服务端添加音乐目录」+ [刷新] | 契约不符（music-plugin 端点漂移）→ 能力位缺位则入口隐藏 + 设置说明（M4 出口=契约差异清零或有 ADR） | Experiment 开关关 → 对普通用户不可见 |
| music.player 播放器 | 缓冲 + 歌词对齐中 | 队列空置灰 | 音质/流失败 → [重试][切换音质版本] | 同上 |
| music.playlists 歌单 | 骨架 | 「暂无歌单 · [新建歌单]」 | 失败重试 | 家庭共听歌单（MUS-24 拆分后仅家庭内） |

> 契约警告（pm-01 MUS）：music-plugin 实为 /api/music/tracks|artists|favorites|scan|stream，docs 的 lyrics 端点不存在 → 页面字段一律以契约盘点表（arch-08 §8.1）为准；M4 契约基线化先于功能开发。

---

## 8. book 域页面与三态矩阵（M5 beta）

| 页面 | 加载态 | 空态 | 错误态 | 无权限态 |
|---|---|---|---|---|
| book.library 书库 | Skeleton + 元数据刮削状态指示 | 「书架为空 · [上传书籍]」 | 契约漂移（/api/books vs /api/book/items）→ M5 出口前二选一改一侧（pm-02 M5） | Experiment 开关 |
| book.reader 阅读器 | 首章渲染进度；EPUB 解析中转圈 | （入口置灰：无未读项） | 渲染失败 → 「此书无法打开 · [查看详情][用外部打开]」；排版溢出 → font_scale 限制提示 | kid：分级/时段锁定（R8/S8） |
| book.tts 朗读 | 跟读高亮加载 | 「无可朗读内容」 | 本地/服务端能力缺位 → 入口置灰（BOO-14 拆分为 Should 项） | — |

> BOO-12 排版四旋钮（字体/大小/行高/边距）+ font_scale≥1.25 大字是 R5/S8 硬验收（pm-03：排版不溢出、进度按 cfi 上报、多设备续读误差 <1 页）。

---

## 9. lobby 域页面与三态矩阵（M2 首发）

| 页面 | 加载态 | 空态 | 错误态 | 无权限态 |
|---|---|---|---|---|
| lobby.home 首页 | 骨架 | 新用户 → 「还没有游戏 · [扫描库][管理来源]」 | DB/同步失败 → 分段降级 | kid：时段锁定横幅 |
| lobby.library 游戏库 | 全量装载中（games_page reload → mpsc 回主线程）；现状 lib_layout 网格/列表持久化 | **空库引导已存在**（games_page.rs:68 guide）→ 升级为「三步引导：添加来源 → 扫描 → 刷新」 | 扫描失败 inline + [重扫]；DB 读取失败 → page 错误 + 保留旧列表 | kid：分级过滤 |
| lobby.detail 详情 | 封面/元数据加载 | （由库页进入，不适用） | 数据缺失字段占位「未知」 | — |
| lobby.launch 启动 | 加载遮罩 + 核心下载进度（一键下载→校验→自动续启，pm-03 kid 故事验收） | 无可启动项 → 按钮置灰 | 核心缺失 → **冲突中心接管**（不弹裸错误）；模拟器启动失败 → 「启动失败 · [查看日志]」 | kid：时段限制启动 |
| lobby.emulators 模拟器 | 列表装载 | 「未配置模拟器 · [自动安装]」 | 下载失败 [重试]；BIOS 缺失 → 引导 | — |
| lobby.steam Steam | 扫描中 | 「未检测到 Steam 库 · [手动指定路径]」 | steam.exe 缺失 → 引导安装 | — |
| lobby.sources 来源 | — | 「无来源 · [添加目录]」 | 路径失效 inline | — |
| lobby.conflicts 冲突中心 | 清单装载 | 「暂无冲突」 | — | 管理员操作项（删 ROM）需权限 |
| lobby.sync 云同步 | 同步状态轮询 | 「已是最新」 | outbox 积压 → 警告 + [手动同步] | — |
| lobby.stats 统计 | 装载 | 「暂无数据」 | — | kid 统计对家长可见（PIN） |
| lobby.catalog 目录中心 | 列表装载 | 「目录为空 · 服务端未启用」+ capability 缺位则隐藏 | 包下载失败 [重试] | 管理员 |
| lobby.admin 管理后台 | 装载 | 「暂无用户」 | 操作失败 inline + 审计日志 | **仅管理员**（lobby LOB-26；403 → 无权限态） |
| lobby.screenshots 截图录制 | — | 「暂无截图」 | 磁盘写失败 → critical 通知 | — |

> lobby 现状是「每页自带 HeaderBar + adw::NavigationView 全局页栈」（main.rs:2181-2187 page_login/library/settings/register/emu + 对话窗 open_conflict_center/open_package_dialog/open_template_dialog）→ 迁移后：域内页 = NavStack 条目；对话型（冲突中心/来源/包/模板）保持 Dialog PaneKind；admin/register 保持独立页但挂 RouteGuard。

---

## 10. 全局五态规范（所有页面强制）

| 状态 | 规范 | 组件落点 |
|---|---|---|
| 加载 | 首载 Skeleton（shimmer 1.5s）；翻页底部 Spinner；**刷新静默**（不清空旧数据）；>800ms 才显示转圈（防闪烁） | components/skeleton.rs + virtual_list.rs loading_state |
| 空 | 插画/图标 + 标题 + 副标题 + **主操作 + 次操作**（界面交互 §7.2 六场景文案表）；每组件必须实现 empty_state | 各页 + components/empty_state.rs |
| 错误 | 四级 inline/toast/page/modal（界面交互 §7.1）；网络断开有专属页；401=强制登出流；重试必须可点 | components/toast.rs + 各页 error slot |
| 无权限 | 拦截页：插画 + 「访问受限」+ [登录/切换账号] + [联系管理员]；kid 时段锁定用模态（禁关闭） | shell 级 guard 页 |
| 正常 | 数据到达即渲染；局部失败局部降级（首页分区、搜索分区） | — |

**状态机模板**（界面交互 §5.1）：`idle/loading/loaded/error/empty/interacting` × `FETCH_START/FETCH_SUCCESS/FETCH_ERROR/USER_ACTION/RETRY/CLEAR`，每页按六步闭环实现（状态机→事件→副作用→动画→a11y→测试用例）。

---

## 11. 快捷键入口

### 11.1 全局键（ShortcutRouter 保留键，任何页面生效）

| 键 | 功能 | 备注 |
|---|---|---|
| Ctrl+K / Meta+K | 打开全局搜索 | lobby 已有实现（main.rs:3015-3027），迁移为壳层保留键 |
| Ctrl+Tab / Ctrl+Shift+Tab | 下一个/上一个域 | 循环，防抖 500ms |
| Alt+1~5 | 直达域（Media/Vision/Music/Book/Lobby） | 隐藏域跳过编号【待确认：music/book 隐藏时编号是否重排，建议不重排防肌肉记忆错乱】 |
| Ctrl+, | 设置 | — |
| F11 | 全屏切换（壳级 kiosk） | COM-13 开机 kiosk |
| Ctrl+Q | 退出（播放/游戏进行中弹确认） | media gui.rs:2044 关闭守卫同款语义 |
| Ctrl+↑/↓ | 音量微调 1% | 全局 |
| Esc | 返回/关闭/退全屏（焦点域优先） | — |
| F5 | 刷新当前域列表（media gui.rs:1994 已有） | 焦点域 |

### 11.2 媒体键与系统键（客厅场景）

- **媒体键（播放/暂停、上一曲、下一曲、停止）** → MediaSession 代理（fe-03 §5）：焦点域在播放/放映/阅读态时消费，否则透传。
- **实现机制【待确认】**：GTK4 不直接投递 Windows VK_MEDIA_* / WM_APPCOMMAND；候选方案 ①win32 RegisterHotKey + 消息钩子注入 hermitix-ui 输入模块 ②gdk win32 surface 事件过滤。需 W1 实测验证可行性，不阻塞 M1（先用 F5/F11/空格等效组合键兜底）。
- **音量键/手柄键翻页**：BOO-13 要求音量键翻页 + 手柄支持 → 同样走输入桥（fe-03 §7 COM-10）。

### 11.3 焦点域键（ShortcutRouter 路由表，仅当前域消费）

Space=播放/暂停/翻页/确认；Enter=打开详情/激活；←/→=快退快进/翻页/切换；↑/↓=音量/列表导航；M=静音；F=全屏；I=信息面板/沉浸；N=批注/夜间模式；Ctrl+S=截图/保存；1-9=进度跳转 10%~90%；/=列表过滤聚焦（界面交互 §4.1 全表）。

---

## 12. 待确认清单（前端侧）

| # | 事项 | 影响 | 建议默认值 |
|---|---|---|---|
| F1 | lobby.login 独立路由是否保留 | 页面计数 39/40 | 并入 shell.login 注册分支 + admin 开关 |
| 1 | 域实例是否缓存（内存 vs 500ms 切换预算） | 切换体验/NavStack 恢复 | 首发不缓存，仅记 last_route |
| F2 | 媒体键/手柄键输入桥机制 | COM-10/BOO-13 验收 | RegisterHotKey+消息钩子，W1 实测 |
| F3 | Alt+1~5 在隐藏域时的编号 | 快捷键稳定性 | 编号固定不重排 |
| F4 | kid 上传/下载是否 PIN 管控 | COM-12 细则 | M3 期再定，先不做 |
| F5 | 首页分区单域失败的降级文案 | COM-11 验收措辞 | 「该域暂不可用」+ 重试 |
| F6 | XS<800 底部 Tab 与 Sidebar 双入口的焦点管理 | 无障碍 | kiosk 场景默认全屏 MD 布局，XS 仅窗口化兜底 |

> 与 phase1 共享的待确认不在本表重复（mDNS 已由 arch-08 §8.3 终裁 `_hermitix._tcp.local.`；契约基线以服务端实测为准已闭环）。
