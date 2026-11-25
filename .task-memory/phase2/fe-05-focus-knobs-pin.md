# fe-05 专注模式 / 阅读四旋钮 / kid PIN（Domain UX 收尾）

> 作者：颜可心（前端体验工程师，fusion-refactor 团队）
> 收尾性质：闭合 fe-02 §3（font_scale 叠加承诺）、fe-02 §2.2（Toast 专注接管）、fe-01 F4（kid PIN UX）三个引用欠账
> 配置坐标：hermitix-htpc/config.example.toml 的 [media].cinema_mode、[vision.slideshow]({interval_sec,transition,order,loop,end_action,start_immersive,caption_enabled,caption_mode,ken_burns})、[vision.slideshow.music]({duck_for_caption})、[book]({default_font,font_size,line_height,margin_ratio,theme})、[theme].font_scale、[parental]({enabled,pin_hash,max_daily_minutes,blocked_categories,allowed_domains})

---

## 1. 专注模式三域规则

### 1.1 media 影院模式（cinema_mode）

- **进入**：播放中按 `C`（影院）/ 播放器 OSD「影院」按钮；条件=已持 GpuExclusiveGuard + AudioExclusiveGuard。
- **形态**：全屏（FullscreenGuard 登记）+ 熄灯遮罩（屏幕外圈 dim 遮罩层，CSS `.cinema-dim`，不动系统亮度）+ 字幕增强（`[media].subtitle_font_size` 默认 18，影院态自动 +2 且走 shadow 衬底保证 4.5:1）+ 控制栏 3s 自动隐藏（界面交互 §2.2 状态机：暂停/缓冲/错误 = 强制 Visible）。
- **退出**：`Esc`/`C` 再按 → 先退影院态（窗口化播放保留）→ Guard 随播放结束 Drop。
- **Guard 协作时序**：双击卡片 → FullscreenGuard::try_acquire(media) → GPU/Audio try_acquire（500ms 内轮询）→ 影院态生效；Guard 被新域请求抢占 → 广播请求 → 宽限内结束播放 → 降级文案见 fe-03-shell-nav-state §2（软解提示）。

### 1.2 vision 沉浸放映（start_immersive / ken_burns / caption + duck_for_caption）

- **进入**：时间线工具栏 ▶ / 相册「放映相册」/ 多选悬浮 ▶ / 侧栏右键「放映」（界面交互 §2.4a 六入口）→ SlideshowController 启动即按 `[vision.slideshow].start_immersive` 进沉浸；`ken_burns` 可选运镜。
- **音频协作**：VIS-37 背景音乐（`[vision.slideshow.music].playlist_id`）持 AudioExclusiveGuard **共享模式**；`duck_for_caption=true` 时解说行进音乐降至 30%（M4+ 依赖 MUS 引擎，VIS-16 未闭环则放映无音乐不阻断）。
- **退出**：`S`/`Esc`/顶部 ■ → 恢复进入前视图与索引（放映位置不持久化）；配置面板（⚙/右键抽屉）修改即时生效并写回 config。
- ** Guard 时序**：放映=FullscreenGuard 持有者；放映中切域 → 广播请求 → 放映暂停让出（不丢会话，回 vision 可从当前张继续）。

### 1.3 book 阅读沉浸

- **进入**：阅读器全屏（双击/`F`）→ 工具栏自动隐藏（鼠标移动/按键唤出 3s）；`N` 夜间模式（护眼色温，读 `[book].theme=dark/sepia` 派生，不动全局令牌）。
- **Guard 协作**：阅读持 FullscreenGuard 登记（防 kiosk/COM-14 屏保抢占——专注阅读 10min 不进屏保）；TTS 朗读（BOO-14）走 AudioExclusiveGuard 共享，朗读时媒体键映射到上一段/下一段。
- **退出**：`Esc` 退全屏 → 书架；关闭守卫=阅读中直接关窗不确认（无外部进程数据风险），但**未同步的 cfi 进度必须 flush**（BOO-04 心跳、多设备误差 <1 页验收）。

### 1.4 专注模式下 Toast/通知接管规则表（引用 fe-03-shell-nav-state §4，不重复定义）

| 通知级别 | 影院/放映/阅读专注中 | 依据 |
|---|---|---|
| Critical | 内嵌顶浮条 5s 自动消失，不遮画面中心 | fe-03 §4 已定 |
| Normal | 只入通知列表 + 铃铛红点，不弹 Toast | 同上 |
| Info | 静默入库不提示 | 同上 |
| 域特例 | vision 放映断连 5 次只 Toast「网络异常, 已暂停」（pm-03 验收原文）；media 播放中「转码完成」只走列表红点 | pm-03 图片故事 |

### 1.5 Esc 三级行为（对齐 fe-03-shell-nav-state §3）

先关浮层（Toast/OSD/配置抽屉）→ 退沉浸（影院/放映/阅读 → 窗口化）→ 出域（回 shell.home）。三级在播放/放映/阅读进行中的退出**不做二次确认**（专注态误触成本=再进一次，低于打断成本）；唯一例外=正在写入的批注草稿（vision save_pending 未完成时 Esc 提示「保存中…」并等完成码）。

## 2. BOO-12 阅读器四旋钮 × 全局 font_scale 叠加规则（还 fe-02 §3 的账）

**叠加公式**（Aa 面板四旋钮 = 域内设置，全局 font_scale = Profile 级乘数，二者相乘并存）：

```
最终字号 px   = clamp( book.font_size × theme.font_scale , 12 , 32 )
最终行距      = book.line_height          （1.2~2.0，默认 1.6，不乘 font_scale）
最终边距比例  = book.margin_ratio        （0~0.25，默认 0.1，不乘 font_scale）
阅读器主题    = book.theme（light/dark/sepia）仅覆盖阅读器渲染区，不改全局 theme.mode
```

- **clamp 规则**：≥32px 时 Aa 面板字号滑条到头并提示「已达最大可读字号」；≤12px 同理。防 R5/S8「排版不溢出」验收失败（pm-03：font_scale≥1.25 时书内默认 16 → 20px，仍在限内）。
- **优先级表**：

| 调整来源 | 写去哪里 | 对全局的影响 |
|---|---|---|
| 阅读器 Aa 面板（临时/常驻） | 写 `[book].font_size/line_height/margin_ratio/theme`（持久化，按书可选「仅本书」【F16】） | **不动** `[theme].font_scale`（保留爷爷档全局基底） |
| 设置→外观（全局大字） | 写 `[theme].font_scale`（0.9/1.0/1.25/1.5 四旋钮） | 全域生效，阅读器按公式同步变 |
| 紧急「仅本书放大」 | 书级覆盖存域缓存（book.db/book_meta），空=继承 [book] | 不动全局与 config【F16】 |

- **一致性**：与 config.example.toml [book] 段逐字段对齐（font_size=16/line_height=1.6/margin_ratio=0.1/theme="sepia"）；font_scale 范围见 fe-02 §3（0.875~1.25 docs 口径 vs 四旋钮 1.5，F8 待确认未变）。
- **compact_mode 不参与叠加**：阅读器固定舒适布局（紧凑模式只影响列表密度）。

## 3. kid PIN 流程（fe-01 F4 的 UX 方案）

### 3.1 PIN Modal 形态

- 模态窗口（焦点陷阱，Esc 不可关），6 列 2 行大按钮数字键盘（按钮 ≥48px，遥控方向键可达；**随机布局可选**：开=防窥屏，默认关【F17】）+ [删除]/[确认]；密码长度 4~6 位可配置（默认 4， argon2id 校验 `[parental].pin_hash`）。
- 标题随场景：到点锁定=「今日时长已用完」；越权访问=「此内容需要家长验证」；修改 PIN=「输入当前 PIN」。

### 3.2 错误与锁定策略

| 连续错误 | 后果 |
|---|---|
| 3 次 | 冷却 30s（确认键倒计时禁用，展示剩余秒数） |
| 5 次 | 锁定 5min + Critical 通知「多次 PIN 尝试失败」入通知中心 + 日志（COM-08） |
| 成功 | 计数器清零；锁定期内正确 PIN 也不放行（时间未到） |

PIN 修改：设置→家长控制→[修改 PIN] 必须**先验旧 PIN** → 新 PIN 输入两次一致 → argon2id 重哈希写回（pin_hash 落盘权限与 tokens.json 同规则收紧，arch-05 凭据存储裁决）。

### 3.3 与 [parental] 段衔接流程（文字版）

```
内容过滤（blocked_categories/allowed_domains）→ 域查询层钩子静默过滤（COM-12，不在 PIN 流程内）
家长开启 COM-12（enabled=true）→ kid Profile 播放/越权 → PIN Modal
   ├─ 验证成功 → 放行（单次）或 +30min 延长（max_daily_minutes 到点场景，pm-03「PIN 验证后延长 30 分钟精确生效」）
   └─ 失败 → §3.2 冷却/锁定
到点/就寝锁定 → 模态锁定（播放暂停、列表不可交互、唯一出口=[PIN 延长]，引用 fe-03 §1）
退出 kid Profile → 需重新 PIN（防娃借延长窗口切号）
```

## 4. 引用闭合关系

| 引用点 | 出处 | 本文件闭合处 |
|---|---|---|
| BOO-12 四旋钮 × font_scale 叠加规则 | fe-02 §3 承诺「在 fe-03 定义」 | §2（公式+优先级表+config 一致性） |
| Toast「专注模式接管（fe-03 §4）」 | fe-02 §2.2 | §1.4 接管规则表（基础规则仍引用 fe-03 §4 不重复） |
| kid PIN UX 方案 | fe-01 F4 | §3 |
| 到点锁定模态「[PIN 延长] 唯一出口」 | fe-03-shell-nav-state §1 | §3.3 流程末行 |
| Esc「先关浮层→退沉浸→出域」三级 | fe-03-shell-nav-state §3 | §1.5 |
| config.example.toml 四段配置 | hermitix-htpc/config.example.toml | 全文对齐 |

## 5. 待确认

| # | 事项 | 建议 |
|---|---|---|
| F16 | 阅读器「仅本书」排版覆盖是否首发做 | M5 首发只做全局 [book] 四旋钮，书级覆盖进 M6 |
| F17 | PIN 键盘随机布局默认值 | 默认关（kid 遥控输入稳定性优先），家长可开 |
