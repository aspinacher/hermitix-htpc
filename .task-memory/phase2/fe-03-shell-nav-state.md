# fe-03 壳层导航与状态管理（UiShell / ShortcutRouter / Notification / MediaSession）

> 作者：颜可心（前端体验工程师，fusion-refactor 团队）
> 输入：arch-02 §2.3~2.7（Guard 时序/四通道/域懒加载/启动编排）、arch-03 ADR-005/006/007、界面交互.md §3.3/§4、pm-03 家庭场景验收
> 落点：crates/hermitix-ui/src/{shell.rs,router.rs,shortcut.rs,notification.rs,media_session.rs,guards/fullscreen.rs}

---

## 1. UiShell 组装与 NavStack

`UiShell::build(ctx) -> UiShell`（app 启动 Phase 0 同步壳 <300ms，arch-02 §2.7）：

```
UiShell
├── ApplicationWindow（主窗，单实例；kiosk=无边框全屏，ADR-008）
│   ├── HeaderBar：[Logo][🔍Ctrl+K][🔔通知][账号/家长PIN][⚙设置]
│   ├── Box::horizontal
│   │   ├── Sidebar(NavRail)：首页/视频/图片/音乐/书籍/游戏/最近/设置
│   │   └── Content
│   │       ├── NavStack（当前域页面栈）        ← router.rs
│   │       └── ToastOverlay（critical toast 挂载点）
│   └── StatusBar：域切换指示/后台任务/网络/版本
├── Modal 层：PIN 锁屏/关机守卫确认（焦点陷阱）
└── 注册：ShortcutRouter（窗口级 EventControllerKey，Capture 相位）
```

- **NavStack**：`push(route)/pop()/replace(route)`；语义参照 lobby 实测 adw::NavigationView（main.rs:1124、2181-2187），但基座回 GTK4（arch-05）；转场 200ms slideHorizontal+fade（界面交互 §6.2）；每域独立页栈快照 = `(domain, last_route)`，回域重建。
- **路由守卫**：Login/Parental/Capability/Experiment 四类（fe-01 §2.3）；kid 时段到点锁定是**模态**（禁关闭，[PIN 延长] 唯一出口）。

---

## 2. 域切换 UX 规格（500ms 防抖）

**时序**（arch-02 §2.5 + arch-06）：点击 Tab → `switching` AtomicBool 置位（500ms 防抖，重复点击只响最后一次）→ 旧域 shutdown（abort_all + Drop Guards，毫秒级）→ 新域 init **同步壳**（注册路由/快捷键/挂页面骨架 <50ms）→ `NavStack::replace(域默认路由)` → **本地缓存快照首渲染** → 网络数据经 UiMsg 异步回灌 → StatusBar 指示清除。

**降级提示文案**（Guard 降级与失败，arch-02 §2.3「禁 panic」落地为对用户文案）：

| 场景 | 触发 | 用户可见 |
|---|---|---|
| 防抖中再点 | 500ms 内连点 | 无感丢弃（仅 StatusBar 微标闪烁，不做 toast 防扰民） |
| 切换被 Guard 争用 | 旧域持 GPU 播放中，新域要放映 | Toast「正在结束当前播放以切换…」（500ms 宽限内完成即无感） |
| GPU 抢占失败 | 4K 播放↔放映互抢 | **降级软解** + Toast「已切换为软解，画面可能卡顿」；音频降级同理「已切换为共享音频」 |
| 旧域数据未保存 | 批注保存中/上传队列忙 | 切域前等同步保存（save_pending 完成码）；超 2s → Toast「部分更改已保存，其余将在后台继续」 |
| 新域 init 失败 | 域 crate panic 被 hook 捕获 | page 级错误页「页面加载失败 · [重试] · [查看日志]」，进程不退出（panic.log 已落盘，ADR-002） |
| 切域中退出应用 | Ctrl+Q 与切换竞态 | 关机守卫确认（media gui.rs:2044 同款保护语义：播放中必须先确认） |

**验收口径**：4K↔相册切换 P95 <500ms、×100 零死锁零崩溃（arch-06 + pm-02 M1 出口）；切换中不允许出现「白屏 >1 帧」——壳与本地快照保证。

---

## 3. ShortcutRouter（焦点域路由 / 全局保留键 / 媒体键代理）

```rust
pub enum KeyScope { Global, FocusDomain }
pub struct ShortcutBinding { scope: KeyScope, key: String, action: ShortcutAction }
pub enum ShortcutAction {
    Global(GlobalCmd),        // OpenSearch / NextDomain / PrevDomain / GotoDomain(n) / Settings / Fullscreen / Quit / Volume(n)
    DomainCommand(&'static str), // 转发给活跃域 shortcuts.rs 的命令名
    ProxyMediaKey(MediaKey),  // 交给 MediaSession
}
```

- **登记点**：壳注册 Global 保留键（fe-01 §11.1）；域 init 时 `DomainLifecycle::shortcuts()` 注册 FocusDomain 键；域 shutdown 注销。捕获相位=Capture（lobby 实测 main.rs:3016-3027 做法），未消费的键 `Propagation::Proceed`。
- **焦点域=当前 active 域**：域内键只在沉浸态（播放/查看器/放映/阅读/启动）与列表态间切换语义表；Esc 永远是「先关浮层→再退沉浸→最后出域」三级降级。
- **媒体键代理**：VK_MEDIA_PLAY/STOP/NEXT/PREV → `MediaSession::handle(media_key)`：焦点域存在活动播放会话 → 域消费（播放/暂停/切曲）；否则 → shell.home 续播卡片消费；都无 → 透传系统。实现机制【F2 待确认，RegisterHotKey+消息钩子，W1 实测】。
- **媒体键 → 映射客厅遥控**：通用遥控发送的是方向键/Enter/OK/Esc，GTK 原生可收；HiDPI 触屏与线性输入不做特殊化（COM-10）。

---

## 4. NotificationCenter（COM-05）

```rust
pub enum NotifyLevel { Critical, Normal, Info }
pub struct Notification { id, level, domain: Option<DomainId>, title, body, ts, actions: Vec<Action>, pinned: bool }
```

| 级别 | Toast | 列表持久 | 声音 | 动作 | 场景 |
|---|---|---|---|---|---|
| Critical | ✅ 持久不自动消失 | ✅ | ✅ | [查看][忽略] | 更新可安装确认（COM-07：安装前 critical 确认，pm-03 更新故事）、磁盘不足、家长锁定解除、核心下载完成 |
| Normal | ❌ | ✅ | ❌ | 点击跳转来源页 | 转码完成/扫描完成/下载完成/同步冲突 |
| Info | ❌ | ❌ | ❌ | — | 后台静默事件 |

- **分组**：按域 + 按时间（今天/昨天/更早），maxPerGroup 10；清除全部；置顶 pin（界面交互 §3.3）。
- **专注模式（focusMode）**：播放/放映/阅读/启动沉浸态时，Normal 不弹列表红点只入列，Critical 用**内嵌浮条**（不打断全屏画面）；退出沉浸统一补显。
- **数据来源**：服务端 WsClient 事件 + 域本地事件（转码/扫描/下载/上传），经 UiMsg/DomainEvent 两通道汇入（ADR-005 四通道）；COM-05 交接点 6 DTO 字段以契约为准（arch-08 §8.1）。
- 入口：HeaderBar 铃铛（红点=未读 critical）+ StatusBar 计数。

---

## 5. MediaSession 交互规格（跨域唯一播放态）

```rust
pub struct MediaSession { domain: Option<DomainId>, state: PlayState, title, cover, position, duration, queue_len }
pub enum PlayState { Playing, Paused, Buffering, Ended }
```

- **唯一性**：同时仅一个 MediaSession（音频/视频播放互斥由 AudioExclusiveGuard/GpuExclusiveGuard 仲裁，arch-02 §2.3，UI 层只展示仲裁结果）；音乐领域常驻迷你播放器（界面交互 §2.5：底部 96px）与视频全屏播放器**不并存**——后者抢占时迷你条折叠为 StatusBar 曲目条。
- **状态机**：Playing ⇄ Paused（Space/单击/媒体键）；Buffering 显示转圈（暂停时缓冲区满也显示）；Ended → 队列有下一项自动续播 + Toast「已播放下一项」。
- **跨域交互**：在 vision 时代码听音乐=迷你条保持播放；切走 music 域时音乐会话**继续**（播放不随域 shutdown 中断——音乐后台播放需 music 域注册 background 播放任务 + AbortHandle 存域实例；此条涉及域 shutdown 语义，**待确认 F12**：music 域 shutdown 是否放行后台播放，建议 music 特判「非 active 但后台存活」，与 arch-02 §2.5 单实例域冲突，需架构师裁决）。
- **心跳与进度上报**：播放中 tokio 定时心跳（流程F/G 复合键语义，服务端 schema 已落实，pm-04 风险：续播 <5s 精度）；退出播放（关闭守卫确认）时最后位置 flush 上报。
- **系统集成**：Windows SMTC（System Media Transport Controls）映射 MediaSession 状态（标题/封面/播放控制）**待确认 F13**：能否在 GTK4 Rust 侧接 SMTC（需 winrt/com 桥），不接则系统媒体键控制不可见于锁屏界面；降级=RegisterHotKey 兜底。

---

## 6. 状态管理（线程模型）

- **每域一条 UiMsg 通道**：`async_channel::unbounded<UiMsg>`；工作线程（网络/DB/解码）**只发纯数据消息，不触碰任何 GTK 控件**（media gui.rs 头注释铁律，实测三端唯一正确姿势）；主线程 `glib::spawn_future_local` 消费。
- **主线程状态**：`Rc<RefCell<PageState>>` 短暂借用、不跨 await 不跨线程（media 头注释规则原文保留为域编码规范 fe-04 §4）；刷新/轮询防重入 `AtomicBool`（gui.rs 防连点叠加模式）；转码轮询有上限（POLL_LIMIT=150×2s）。
- **域逻辑层无 gtk**：types/api/logic 层可 `cargo test` 无 display；UI 表现层以 headless 编译 + 导航冒烟验证（arch-06 分层设槛）；xtask grep 门禁：net/cache/core/ui 之外的逻辑层出现 `use gtk` 即失败。
- **lobby 改造项**：db_actor/std mpsc（main.rs:105/2958、games_page.rs:79、hermit-sync:89）→ UI 侧收口为域 UiMsg；域内 mpsc 合法（ADR-005 修订 1）。
- **全局四通道**（ADR-005）：UiMsg / DomainEvent{LogoutRequired, ParentalTimeout, ThemeChanged} / Config watch(version) / WsClient；新增变体走 ADR-005 修订流程。

---

## 7. 无障碍与客厅输入（COM-10 升 Should，R5 爷爷场景）

| 能力 | 规格 | 落点 |
|---|---|---|
| 大字 | font_scale≥1.25（1.5 档更强）；按 Profile 默认值（grandpa=1.25）+ 设置可调；fe-02 §3 实现机制 | ConfigStore appearance + theme CSS |
| 方向键/遥控导航 | 列表/网格/树全键盘可达（↑↓←→/Home/End/PageUp/Down + typeAhead）；焦点环 2px primary 常显；焦点顺序=视觉顺序（界面交互 §4.2） | components/virtual_list + a11y |
| 焦点陷阱/恢复 | Modal/抽屉焦点锁定；关闭恢复上一焦点 | components/modal |
| 角色与语义 | mediaGrid=grid、card=gridcell、progressbar/slider/searchbox/log/navigation/tablist；aria-live：状态 polite、告警 assertive | 组件骨架预置 |
| 读屏公告 | 页面加载完成/搜索结果 X 项/播放暂停继续/音量 X%/已加入分类/转码完成/更新可用 | i18n + 公告队列 |
| 缩放 | 100%~400% reflow（XS 断点布局兜底） | 响应式 |
| 手柄 | dpad/左摇杆=方向键，A=Enter，B=Esc，菜单键=右键；**输入桥【F2/F14 待确认】**：GTK4 无手柄 API，候选 XInput 轮询线程→注入键事件（W2 实测）；lobby 手柄映射面板（界面交互 §2.7）保持域内 widgets | 壳输入模块 + lobby widgets |
| 触屏 | 大点击热区 ≥48px（对应 BtnSize Lg48）；滑动手势=翻页/切换 | 组件 |

**验收**：R5 走查（grandpa Profile 仅遥控）：开机→首页→续播→播放控制→退出，全程无鼠标可达（M3 出口，COM-10 升 Should 后）。

---

## 8. 待确认（本节新增）

| # | 事项 | 影响 | 建议 |
|---|---|---|---|
| F2 | 媒体键/手柄输入桥机制 | COM-10/BOO-13 验收 | RegisterHotKey + XInput 轮询，W1/W2 实测 |
| F12 | music 后台播放与「域 shutdown 即销毁」冲突 | MediaSession 跨域连续性 | music 域特判后台存活，或接受「切域即停」并在 UX 明示；需架构师裁决 ADR-005 |
| F13 | Windows SMTC 集成 | 锁屏/耳机线控 | 降级 RegisterHotKey 兜底 |
| F14 | 手柄桥归属壳还是 lobby 域 | 组件提升（ADR-006） | 壳层（COM-10 横切），lobby 映射面板留域内 |
| F15 | 防抖窗口内 StatusBar 指示的最小视觉形式 | 防扰民 | 侧栏 Tab 微暗 100ms 即可 |
