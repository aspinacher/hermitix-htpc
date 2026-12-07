# 05 前端实现 · 卷 F2（§2-§4）

> 母册：05-前端实现详设.md（卷 F1）。

## 2. 四 Profile 体验差异矩阵

### 2.1 首页内容与入口集合

| 维度 | dad | kid | mom | grandpa |
|---|---|---|---|---|
| 首页 continue 卡片 | 已启用域全量（继续观看/阅读/游玩；standard 三域/full 七域） | COM-12 过滤后（适龄分级内），隐藏越级项 | 已启用域全量 | 仅照片/电影/书架三项的 continue |
| 首页最近添加 | 已启用域全量 | 过滤后 | 已启用域全量 + 上传入口常驻 | 过滤后，仅照片与电影 |
| 侧栏域入口 | 已启用域 + 首页 + 最近 + 设置 | dad 勾选的域 + 首页；未勾选域 Tab 不渲染 | 已启用域 + 首页 + 最近 + 设置（家长治理除外） | 首页 + 照片 + 电影 + 书架四项大字磁贴（SC-08） |
| HeaderBar | 搜索/通知/账号菜单/设置 全 | 搜索/通知（过滤后）/账号（受限菜单） | 同 dad 但无家长控制 | 搜索/通知/账号三项，图标放大一档 |
| 默认 font_scale | 1.0（按 01-需求实例默认） | 1.0 | 1.0 | **≥1.25 预置** |
| 输入设备 | 键鼠 + 遥控 | 遥控 + 手柄 | 触屏/键鼠/遥控 + 手机扫码 | 仅遥控方向键/确认/返回 |
| 受限交互 | 无 | 见 §2.2 | 无系统限制 | 建议关闭更新/新功能提示；无家长治理权 |
| 首次进入引导 | 配对 → 成员列表 | dad 授权创建（Q2 待裁） | 扫码配对 | 三键图文引导卡 |

### 2.2 COM-12 kid 三个受限交互的 UX 规格

**① 过滤结果降级提示（安静过滤 + 计数说明）**：kid 的列表/详情查询层经 `DomainInstance::parental_filter()` 静默过滤，不在卡片上打「已过滤」标。仅在以下两处显示一次性的说明：
- 列表底部一行弱提示（ink-3，不抢焦点）：「已按家长设置隐藏 N 项」——N=0 时不渲染（防每日骚扰，R-4 误拦截回归基线）；
- 越级详情直达时（深链/搜索命中越级项）→ 不渲染详情页，落 §2.2③ 的 PIN 流程。
判定口径：越权内容拦截率 100%、误拦截 0（30 条回归集，FM-WK-SC06）。

**② 时长到点锁定遮罩**：到点 = `max_daily_minutes` 或时段窗口耗尽。全窗模态遮罩（焦点陷阱，Esc 不可关，唯一出口 = [PIN 延长]）：
- 文案：「今日使用时长已用完」副文案「今天可以先做别的事，或有需要请家长延长」；
- 播放中的会话同步暂停（MediaSession → Paused）并保留进度；后台下载继续但 UI 不可达；
- [PIN 延长] → shell.pin 模态 → 校验成功 → +30min 精确生效（不漂移，写 `kid_unlock_until` 到 meta.db）；退出 kid Profile 需重新 PIN（防借延长窗口切号）。

**③ 越级请求流**：搜索/收藏/深链命中越级内容 → shell.pin 模态，标题「此内容需要家长验证」，副文案「请家长输入 PIN 查看」；成功 → 单次放行（不写持久白名单）；失败 → fe-05 §3.2 冷却/锁定（3 次冷却 30s、5 次锁定 5min + critical 通知）。

### 2.3 font_scale 继承矩阵

| 界面元素 | 继承规则 | 门槛 |
|---|---|---|
| 壳层（Header/Sidebar/首页/设置） | `[theme].font_scale` 全局乘数，四旋钮 0.9/1.0/1.25/1.5 | ≥1.25 时首页卡片网格列数自适应不减（SC-08） |
| 放映解说面板（VIS-16） | 随 font_scale 等比放大；解说行不裁切、不换行溢出 | SC-05 步 8 / SC-08：≥200% 不溢出 |
| 视频字幕（MED-13） | `[media].subtitle_font_size` × font_scale；影院态自动 +2 + 阴影衬底 | ≥200% 不溢出（FM-MED-13） |
| 阅读器（BOO-12） | `clamp(book.font_size × font_scale, 12, 32)`；行距/边距不乘（fe-05 §2 公式） | 无横向溢出（FM-BOO-12） |
| 歌词（MUS-15） | 随 font_scale；无歌词资源时面板隐藏不遮挡 | 同步误差 ≤300ms |

> **VIS-16 解说面板继承是 font_scale 的样板实现**：解说面板字号与行距全部走 `calc(var(--font-body) * var(--font-scale))`，禁止硬编码 px；该规则回流为组件库出厂检查单一项（§5.3）。

**【待产品终裁-Q1｜阻塞 SC-08 验收口径、COM-06 用例数、用户手册 §0.1/§6】grandpa 双形态的 UI 影响**：
- 裁为**独立 Profile**（本文书写口径）：登录页成员列表 4 行；`profile_registry.db` 多一条 kid 元信息之外的 grandpa 记录；家长策略可单独作用于老人（dad 可代管其外观与入口）；实例隔离用例 +1。
- 裁为**外观预设**：登录页 3 行；dad/mom 的 config 增 `appearance.big_font_mode` 开关；COM-03 需支持 per-profile 默认外观；侧栏入口集合由「Profile policy」驱动而非硬编码（本文架构对两态均成立）。
- 前端工作量差异约 0.5 人日（登录页 + 一个开关），**不阻塞开工**；但 SC-08 走查口径与用户手册 §6 需按终裁回改。

> **Q1 落地态注记（2026-12-03）**：已于 2026-11-27 按「独立 Profile」终签（00 §B.1）。当前已实现部分：`Config::for_profile` 对 grandpa 预置 `FontScale::Large`（≥1.25 口径）；登录页成员列表上线（编译期家庭词汇 Union `profiles/` 目录扫描，行三态文案；点击非当前成员走 app `switch::relaunch_with_profile` 先退后起 relaunch，`--profile=<name>` 重算启动参数）。未实现部分（随各自生产消费者）：`profile_registry.db` 持久化（W4+ rusqlite 批）；last_active_domain 已落地（2026-12-05：core `[shell]` 段记录 + 壳层 `resolve_start_domain` 启动恢复，未知名/系统页回落总览）；Q9 设置页家长控制区块已落地（四旋钮绑定 `ParentalPrefs` + PIN 进入门槛状态机 + 首进引导；PIN 服务端校验随账号管理/COM-12 批；`[parental]` 配置段四键解析 + Q9 终签默认策略 + save 收口已于 2026-12-03 落地）。

> **Q2 落地态注记（2026-12-03）**：注册授权双态已全链落地（00 §B.1 终裁=「必须由 dad 授权，他人不可自建」）。服务端：`softGuard` 中间件（无 Authorization 头=匿名放行进 register 由 isFirstUser 判定收口；带头必须有效 Bearer，方案错/令牌无效=401，禁带头静默回落匿名）+ register 内授权块置于格式校验后、重名检查前（未授权调用不得用 409 枚举已存在用户名）；`registration-open` 全局自注册开关已删（语义冲突，不兼容旧代码）。登录页：注册卡（用户名/密码/邮箱三 Entry + 即时校验 `validate_registration` 镜像服务端口径 + 常驻双态提示）上线于成员卡与账号卡之间；提交经 app `register_fn` 走 `/api/auth/register`，成功与登录同一收口（tokenPayload 入会话槽 + user_id cell 回填）；非引导态（表非空）提交得 401/403，人读文案明示「注册需授权」——授权收口本身，非缺陷。

---

## 3. DomainLifecycle 前端侧

### 3.1 域宿主容器与切换时序

域宿主 `DomainHost` = `gtk::Box`（域 HeaderBar 槽 + NavStack 槽 + 域状态浮层槽），由 UiShell 持有且**不随域销毁**——销毁的只是其中挂载的域页面树。这是「切域不白屏」的结构保证。

```mermaid
sequenceDiagram
    participant U as 用户
    participant S as UiShell/NavRail
    participant R as DomainRegistry
    participant O as 旧域(media 4K)
    participant H as DomainHost
    participant N as 新域(vision)

    U->>S: 点击 Tab「图片」
    S->>R: switch_to(vision)
    R->>R: switching.compare_exchange(false,true) // 500ms 防抖，重复点击只响最后一次
    R->>H: freeze() // 旧域画面冻结最后一帧，禁清空（防白屏 >1 帧）
    R->>O: unload()
    O->>O: abort_all + guards.release_all() + persist + 会话移交(如播放中)
    R->>N: load() 同步壳(<50ms)
    N->>N: register_domain_routes / shortcuts / 读配置快照
    R->>H: mount(N 骨架) // Header + 网格 Skeleton 立即渲染
    R->>R: switching.store(false) // ← 500ms 计时止点
    N-->>H: UiMsg::PageSnapshot(本地 items) // 首帧从本地缓存，不等网络
    N-->>H: UiMsg::PageData(网络结果) // 异步回灌替换 Skeleton
    S->>U: 可交互（<500ms，起点=switching 置位；会话移交不计时）
```

### 3.2 计时与三种特殊情形的 UI 表现

| 情形 | 口径 | 前端表现 |
|---|---|---|
| 常规域切换 | 起点=switching 置位；止点=新域骨架可交互 | StatusBar 微标 + NavRail Tab 微暗 100ms，不做 toast 防扰民 |
| 会话移交（BackgroundAudioSession） | **不计时**（02 §5.1 裁决 11） | 底部迷你播放器（96px）与 StatusBar 曲目条保持显示；域 unload 不收没收已交柄的活动会话；ACK 500ms 不到视为已死 → 迷你条落「已停止」+ normal 通知 |
| load 期间 | 同步壳 <50ms + 异步装载不阻断 | 域骨架 → Skeleton 网格 → 本地缓存快照 → 网络回灌；异步装载失败 = 域进入但走空态 + 重试入口（02 §4.2） |
| unload 期间 | abort_all 毫秒级 | 冻结帧 + 新域骨架替换；保存中（批注/上传 pending）显示「正在保存…」，超 2s 落「部分更改已保存，其余将在后台继续」 |

---

## 4. Guard 交互面（UX 契约）

### 4.1 三类 Guard 的 UX 契约表

| 场景 | Guard 行为（02 §5.1） | 用户可见文案与形态 |
|---|---|---|
| MED-18 影院模式 vs 音乐独占 | 影院 force_acquire(Audio) 后到者胜，音乐降级共享 | normal 通知「音乐已让位给影院模式，退出后可恢复」；影院退出音乐回共享，**无爆音**（FM-MED-18） |
| 游戏抢占视频 | 游戏 force_acquire(Gpu+Audio+Fullscreen)，旧域收 request_shutdown(media) | 「保存进度退出」确认窗（含进度百分比与 [退出并保存]/[取消]）；保存完成即切，保存中显示「正在保存进度…」；进度已落 meta.db，回来在首页续播 |
| 屏保接管与唤醒 | COM-14 到点 force_acquire(Fullscreen)，唤醒即释放 | 全屏照片轮播（复用 VIS-16 引擎只读子集）；任意键 1s 恢复原界面、无黑屏闪烁（FM-WK-SC12） |
| 抢占宽限耗尽 | 500ms 单次宽限 → 降级共享，**禁 panic** | Toast「正在释放资源…」→ 失败即降级：GPU→「已切换为软解，画面可能卡顿」；Audio→「已切换为共享音频」 |
| 新域 init 失败 | panic hook 捕获，进程不退 | page 级错误页「页面加载失败 · [重试] · [查看日志]」，panic.log 已落盘 |
| 切域中退出应用 | Ctrl+Q 与切换竞态 | 关机守卫确认（播放中/上传中必须先确认） |

### 4.2 屏保触发抑制条件（前端侧）

| 前台状态 | 屏保计时器 | 依据 |
|---|---|---|
| 视频播放中 / 游戏运行中 / 阅读器打开中 | 冻结（不累计） | 02 功能共存表；FM-COM-14 播放/游戏/阅读中零触发 |
| 上传/下载/转码进行中 | 正常累计（后台任务不抑制） | 02 §5.1 后台任务无冲突 |
| 音频独占持有者活跃 | 正常累计但音乐继续 | 共存矩阵 §2 |
| 键盘/遥控 30s 内有过输入 | 重置计时 | COM-14 |

---

