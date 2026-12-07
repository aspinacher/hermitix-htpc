# 05 前端实现 · 卷 F5（§7-§9）

> 母册：05-前端实现详设.md（卷 F1）。

## 7. 交互状态机（每机 = 状态表 + 迁移条件）

### 7.1 域切换机（UiShell 持有）

| 状态 | 进入条件 | 退出条件 | UI 表现 |
|---|---|---|---|
| Idle | 无切换请求 | 用户触发 Tab/Alt+n | 当前域正常页面 |
| Debouncing | switching 置位 | 500ms 到 或 新请求覆盖（只响最后一次） | Tab 微暗；重复点击无感丢弃 |
| Freezing | 旧域 unload 开始 | 新域 load 同步壳完成 | 冻结最后一帧，禁清空 |
| Mounting | 新域骨架可渲染 | UiMsg::PageSnapshot 到达 | 域骨架 + Skeleton 网格 |
| Hydrating | 快照首帧已渲染 | 网络数据回灌完成/失败 | 骨架渐隐；失败该段错误态 |
| GuardDegraded | force_acquire 宽限耗尽 | 降级共享成功 | Toast「已切换为软解/共享音频」 |
| Failed | 新域 load panic 被捕获 | 用户 [重试]/[查看日志] | page 级错误页，进程不退 |

### 7.2 播放态机（MediaSession，跨域唯一）

| 状态 | 迁移条件 | 备注 |
|---|---|---|
| Idle → Buffering | 打开媒体 | 转圈；硬解失败 10s 内转码兜底（MED-21） |
| Buffering → Playing | 首帧渲染成功 | 进度心跳每 ≈30s 落库 |
| Playing ⇄ Paused | Space/单击/媒体键/Guard 抢占请求 | 抢占请求 = 「保存进度退出」确认 |
| Paused → Playing | 用户恢复 | — |
| Playing → Ended | 播放到末尾 | 队列有下一项自动续播 + Toast「已播放下一项」 |
| 任一态 → HandedOver | 域 unload 且后台播放被 BackgroundAudioSession 接管 | 迷你条保持；不计入 500ms |
| 任一态 → Stopped | 用户退出播放/到点锁定 | flush 最后位置后上报 |

### 7.3 上传机（VIS-36）

| 状态 | 迁移条件 | UI |
|---|---|---|
| Queued | 入队 | 列表项灰态 |
| Uploading ⇄ Paused | 进度回传 / 用户暂停 / 网络断开 | 进度环 + 速率；断开标「等待网络」 |
| Failed | retry 预算耗尽 | 红色 + [重试] |
| Verifying | 服务端回执 sha256 校验 | 「校验中…」 |
| Done | 校验通过 | 绿色对勾 2s 后移出队列 + normal 通知（COM-05） |
| 断点续传 | 重试时按 resume_from 续 | 不重复上传（FM-VIS-36 验收） |

### 7.4 下载机（net::download 全域唯一）

| 状态 | 迁移条件 | UI |
|---|---|---|
| Queued | enqueue | media.downloads / book 详情列表 |
| Downloading ⇄ Paused | 令牌分发/用户暂停 | 进度 + 限速实时值；播放直链优先（带宽让位提示一次） |
| Failed | retry 预算耗尽 | [重试]/[删除任务] |
| Verifying | sha256 校验 | 失败即弃置并提示（不入库、不启动） |
| Ready | 校验通过 | 可离线播/读，标「已下载」角标 |

### 7.5 更新安装确认机（COM-07/COM-05）

| 状态 | 迁移条件 | UI |
|---|---|---|
| Idle | 启动检查 | 无 |
| Available | 发现新版本 | 设置→关于 + StatusBar 提示；新功能提示（grandpa 默认关） |
| Downloading | 用户确认下载 | 后台限速，不抢前台带宽（FM-COM-07） |
| ReadyToInstall | 下载 + 清单校验完成 | **critical 通知 + 安装前确认**：「新版本已就绪，现在安装并重启？」[立即安装][稍后] |
| Installing | 用户确认 | 遮罩 + 进度；禁止取消（防半装状态） |
| Failed | 校验失败/安装失败 | 通知中心 + 关于页给手动下载入口（SC-14 步 3） |
| Done | 重启后生效 | 进度/收藏/设置不丢（ADR-008）断言提示 |

### 7.6 屏保触发抑制机（COM-14）

| 状态 | 迁移条件 | UI |
|---|---|---|
| Monitoring | 首页/列表等非沉浸 | 无操作计时器累计 |
| Suppressed | 播放中/游戏运行中/阅读器打开 | 计时冻结；StatusBar 不显屏保提示 |
| Active | 到点（默认 10min，可配） | 全屏照片轮播接管 FullscreenGuard |
| Waking | 任意键/遥控输入 | 1s 内恢复原界面，无黑屏闪烁（FM-WK-SC12） |
| Sleeping | 唤醒后仍达电源联动时长 | 睡眠/关机（默认关，COM-13） |

### 7.7 Esc 三级行为（全局，fe-05 升为定稿）

先关浮层（Toast/OSD/配置抽屉/搜索浮层）→ 退沉浸（影院/放映/阅读 → 窗口化）→ 出域（回 shell.home）。沉浸进行中**不做二次确认**（误触成本 = 再进一次）；唯一例外 = 写入中的批注草稿（「保存中…」并等完成码）。

---

## 8. 无障碍与客厅输入（COM-10）

### 8.1 全键位映射表（遥控五键 + 键盘，对齐用户手册 §5）

| 作用域 | 按键 | 功能 | 备注 |
|---|---|---|---|
| 遥控 | 方向键/确认键/返回键 | 移动焦点/进入/后退 | 经 CEC 映射为等效键盘事件；无 CEC 硬件零影响 |
| 全局 | Ctrl+K | 全局搜索 | COM-04 |
| 全局 | Ctrl+Tab / Ctrl+Shift+Tab | 下一/上一域 | 仅已注册域 |
| 全局 | Alt+1~7 | 直跳域 1~7（域序=注册序；standard 渠道仅前三有效） | **仅对已注册域有效**（见 §10 修订 7） |
| 全局 | Ctrl+, | 设置 | COM-03 |
| 全局 | F11 / Esc | 全屏切换 / 退出全屏确认 | kiosk 下 Esc 需确认 |
| 全局 | Ctrl+Q | 退出（关机守卫确认） | — |
| 全局 | 播放/停止/上一曲/下一曲媒体键 | 媒体会话代理 | 焦点域无会话则 home 续播卡消费 |
| 视频 | 空格/←→/↑↓/M/F/C/S/1-9/J K L | 暂停/±10s/音量/静音/全屏/字幕/截图/进度 | 用户手册 §5.2 |
| 视频 | OSD [跳过片头] | MED-25 | 无标记记手动跳过点 |
| 视频 | OSD [倍速] 0.5~2.0x | MED-28 | 字幕时钟随速换算 |
| 图片 | ←→/滚轮/R/N | 切图/缩放/旋转/框选批注 | VIS-11/12/21 |
| 放映 | Space/←→/S Esc/C/I/滚轮/⚙ | VIS-16 全表 | §6.3 |
| 音乐 | 空格/←→ | 播放暂停/切曲 | 歌词面板跟看 |
| 书籍 | 空格/←→/方向键/音量键/T/N/B | 翻页三方式/朗读/夜间/书签 | BOO-13/14 |
| 游戏 | F5/F7 | 即时存/读 | LOB-15 |
| 游戏 | 手柄 dpad/左摇杆=A=Enter、B=Esc、菜单键=右键 | 输入桥归壳层（F14 裁决） | LOB-13 映射编辑留域内 |

### 8.2 焦点顺序与对比度门槛

- 焦点顺序 = 视觉顺序（DOM 顺序对齐渲染顺序，界面交互.md §4.2）；跳链（skip link）到主内容；Modal/抽屉焦点陷阱 + 关闭恢复上一焦点。
- 焦点环 2px `--color-primary` 常显，**不得被 hover 态遮盖**；网格导航 ↑↓ 按列对齐（Home/End/PageUp/Down + typeAhead）。
- 对比度：正文 4.5:1、大字（≥18px 或 14px bold）与 UI 元素 3:1、解说面板底衬渐变保 4.5:1；字级 ≥200% 不裁切（字幕/解说/阅读三处验收）。
- 缩放 100%~400% reflow：XS 断点（<800px）布局兜底（侧栏抽屉 + 底部 Tab）。

### 8.3 播报扩展（COM-10 Could 子项，M6）

读屏公告集：页面加载完成 / 搜索结果 X 项 / 播放已暂停·继续 / 音量 X% / 已加入相册 Y / 转码完成 / 更新可用 / 上传完成 N 项。实现 = 全局公告队列（一条 polite live region + 一条 assertive），域侧只发事件不碰 AT；本期 Must 范围不含此子项，组件骨架预留 `aria-live` 挂点，不写死文本。

---

## 9. GTK4/libadwaita 落地

### 9.1 窗口层级与单例

- `gtk::Application::new(Some(APP_ID), Default::default())`（选型 #1：GTK4 0.11 + libadwaita 0.7 基座）。单例锁 = `core::single_instance::acquire(47850 + hash(profile) % 1000)`（绑 127.0.0.1 本地唤醒通道）；第二实例占用即发唤醒命令给首实例后 `exit(0)`（dad/kid/mom 并行槽位不冲突，FM-BD-10）。
- 窗口层级：`ApplicationWindow`（kiosk = 无边框全屏，COM-13）→ UiShell（HeaderBar/Box/NavRail/Content/StatusBar）→ DomainHost → 域页面树；浮层（搜索/Toast/PIN/锁定遮罩/屏保）挂壳级 Overlay，不挂域内（防域切换丢浮层）。
- adw 只做两件事（选型 #2）：① `adw::StyleManager` 跟随应用主题强制明暗（设置控件正确显色）② 设置窗用 `adw::PreferencesWindow` + `PreferencesPage` 家族承载；**其余组件一律 GTK4 基座 + 自绘 CSS**，不全面 adw 化（media/vision 已上线界面零回归）。

### 9.2 组件库既有资产映射

| 旧资产 | 处置 | 新落点 |
|---|---|---|
| media theme.rs(117) + vision theme.rs(182) + lobby theme.rs(100) | **合并** | hermitix-ui/theme.rs（~150 行，单一 CSS 事实源） |
| media library_page Row/封面卡 + vision photo-card + lobby GameEntry 卡 | **提升** | components/media_card.rs（四布局，ADR-006 第二域需要） |
| lobby games_page GridView+ListView+store（原生虚拟化） | **提升** | components/virtual_list.rs |
| 三客户端 MessageDialog / adw::Window 对话族 | **收敛** | components/modal.rs |
| vision ctx_menu / selection / dialogs（域内件） | **平移** | vision/ui/widgets/（不进组件库） |
| Toast / NotificationCenter / MiniPlayer / DomainHost / PINKeypad / LockScreenOverlay / ScreensaverOverlay / DiagnosticPanel | **新建** | components/ + shell（COM-05/COM-14 新功能点，无旧资产） |
| 三客户端登录页各一套 | **不搬 UI，搬能力** | net::auth 门面 + shell.login 重建 |
| vision slideshow/（VIS-16，唯一深卡样板） | **平移 + 提升为共享引擎** | vision/slideshow（COM-14 只读子集复用，不复制代码） |

### 9.3 与 core 的通信面（DTO 归属 core，不属域）

- 每域一条 `async_channel::unbounded<UiMsg>`（工作线程只发纯数据，禁触 GTK；主线程 `glib::spawn_future_local` 消费）；跨域数据流只有三条通道：`HomeCard` → COM-11、`Notification` → COM-05、`DomainEvent`（LogoutRequired/ParentalTimeout/ThemeChanged/SessionHandedOver）封闭枚举广播；其余跨域函数调用 = 违规（cargo deny + xtask conflicts + review 三拦）。
- DTO 归属 `hermitix-core::lifecycle`：`RouteId/RouteDecl/Shortcut/HomeCard/SearchQuery/SearchHit/ParentalScope`；归属 `hermitix-core::events`：`DomainEvent`；归属 `hermitix-core::config`：`Config`（含 theme/appearance/parental/experiments 段，watch<u32> 热重载）。
- 壳层向 core 取的只有 `DomainRegistry::ctx() -> AppCtx{ConfigStore, hermit_db, NetStack}`；UI 不直接握网络句柄。

### 9.4 性能与监控

| 指标 | 目标 | 优化手段 |
|---|---|---|
| 冷启动首屏可交互 | P95 <3.0s（G1） | 壳与首域 load 并行；首帧本地缓存；域库懒 ATTACH |
| 首域 load | P95 <300ms（N2） | 同步壳 <50ms；数据异步装载 |
| 域切换 | <500ms（N4，会话移交不计时） | 冻结帧 + 骨架；本地快照首帧 |
| 滚动/动画 | 60fps，掉帧 <1%（N8） | VirtualList 虚拟化；主线程零阻塞；掉帧 <16ms/帧预算（FM-MED-01） |
| 交互响应 | INP <100ms | 键/点击即时视觉反馈；防抖 150ms |
| 搜索 | 输入→结果 <200ms | 防抖 + 取消上一请求 |
| 全屏进入 | <300ms | 预创建播放器/预加载资源 |
| 内存 | 空闲 <300MB；4K <800MB；音乐常驻 +20MB | 域 unload 释放；BackgroundAudioSession 只持三件 |

**埋点清单**（匿名事件表 + 服务端 audit）：app_start(耗时分位) / domain_switch(起止域, 耗时, 是否降级) / guard_acquire(kind, 持有者, 是否宽限耗尽) / page_enter(route_id, 来源) / card_activate(domain, 目标类型) / search(query 长度, 结果数, 各域命中) / upload(张数, 失败重试次数, 断点续传命中) / download(任务大小, 校验结果) / player_event(起播耗时, 倍速切换, 跳过片头方式) / parental(拦截/误拦截/延长次数/错误 PIN 次数) / screensaver(触发/唤醒/抑制) / update(检测/下载/安装结果) / crash(panic.log 哈希)。

---

