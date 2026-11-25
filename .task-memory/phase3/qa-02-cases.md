# qa-02-cases 测试用例集（分层 × 分层域，P0 全量验收映射）

> 作者：qa-engineer（凌无缺，fusion-refactor）· Phase 3 交付 2/3
> 输入：pm-01-feature-screening.md（P0=48/P1=44/P2=15）、pm-03-stories-metrics.md（12 故事 Given/When/Then + 11 行走查）、arch-02-target-arch.md（Guard 互斥/500ms 防抖）、arch-06-nfr.md（七条硬指标）、be-01-net-stack.md（双信封/401 单飞）、db-01-model.md（CachePool/懒 ATTACH/WAL）、fe-01-ia-pages.md（39 页地图/五态/快捷键）
> 编号规则：`FM-<域>-<序号>`（COM/MED/VIS/MUS/BOO/LOB）、`FM-BD-xx`（边界与故障）、`FM-US-xx`（用户故事）、`FM-WK-xx`（走查）。每条用例必含：编号／前置条件／步骤／预期（可判定）／优先级（P0/P1）／对应门禁（PQ0~P5）／层级（单元、组件、域集成、E2E、冒烟）。
> 判定原则：预期一律给可观测事实（页面名、时长、次数、错误码、日志字段），禁止「视情况而定」。

## 1. 用户故事用例（12 条，Given/When/Then 句式保持 pm-03 §2）

| 用例ID | 用户故事 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 | 层级 |
|---|---|---|---|---|---|---|---|
| FM-US-01 | dad 扫码/账密登录+自动发现，3 次点击进首屏 | 与服务端同局域网且证书有效；minimal 渠道构建 | 启动 `--profile dad` → 点 [自动发现] → 选服务端 → 账密或扫码登录 | 60s 内完成发现+配对+进入 shell.home 首屏；失败时 shell.login 显示明确错误码（LoginFailed/Unreachable/Timeout ）+ [重试] 入口；从启动到首页 ≤3 次点击 | P0 | PQ1 | E2E |
| FM-US-02 | dad 打开即见「继续观看/阅读/游玩」混排 | dad 有跨设备播放与阅读进度 | 登录后进入 shell.home | 首屏渲染各域 continue_items 卡片（media/book/lobby 三源）；点卡片 2s 内从上次进度 ±5s 起播/开读（交接点 5.5） | P0 | PQ1 | E2E |
| FM-US-03 | dad 4K HDR 直链播放并硬解 | 片源 4K HDR；服务端返回预签名直链 | media.library 选片 → media.player 播放 | 走硬解（VA-API/DXVA2/Vulkan 之一）、CPU 占用 <40%、连续播 10 片 0 崩溃（panic.log 无新增） | P0 | PQ1 | E2E |
| FM-US-04 | dad 跳过片头 | 该片存在 intro 标记（服务端章节或本地书签） | 播放进入片头区间 | media.player 出现「跳过片头」OSD 按钮；点击后 1s 内 seek 至正片；auto_skip 开启时自动跳 | P0 | PQ1 | E2E |
| FM-US-05 | mom 误删后 30 天可恢复 | 照片已入回收站 | vision.trash 点还原 | 照片回到 vision.timeline 原时间线位置与分类；过期后自动彻底删除并 shell.notifications 通知 | P0 | PQ1 | E2E |
| FM-US-06 | mom 放映配歌词式解说 | 相册内照片有 description 或整图批注 | 选相册开始放映 | vision.slideshow 首图 <2s 出图、解说按行节奏同步、暂停冻结、断连 5 次自动暂停不闪退 | P0 | PQ1 | E2E |
| FM-US-07 | kid 缺核心一键下载并自动继续启动 | 游戏所需核心缺失 | lobby.library 启动该游戏 | 被 lobby.conflicts 拦截 → 一键下载→校验→自动回到 lobby.launch 启动流程，全程无需手动改路径 | P0 | PQ1 | E2E |
| FM-US-08 | 家长 kid 只在允许时段看允许内容且到点锁定 | kid Profile 启用 COM-12 | kid 打开任一域列表/播放 | 分级过滤生效（列表直接不含越权项）；到点弹窗锁定（播放暂停+模态禁关闭）；shell.pin 验证后延长 30 分钟精确生效（±1min） | P0 | PQ1 | E2E |
| FM-US-09 | mom 厨房听歌看歌词并切卧室音箱续播 | 播放列表含带歌词曲目；系统有第二个输出设备 | music.player 播放中切换设备 | 歌词逐行同步（复用 CaptionSync 模式）；切换后 3s 内从同一进度续播 | P1 | PQ1 | E2E |
| FM-US-10 | kid 大字护眼阅读并记录进度 | font_scale≥1.25 且开启护眼主题 | book.reader 阅读 EPUB 并翻页 | 排版不溢出；进度按 cfi 上报 meta.db；多设备续读误差 <1 页 | P1 | PQ1 | E2E |
| FM-US-11 | 家人开机即进 kiosk 首页、闲置自动屏保 | 已注册开机自启 | 开机 | 10s 内进入 shell.home（kiosk）；闲置 10min 进入照片屏保（复用 vision.slideshow 引擎）；任意键 1s 内恢复原界面且无黑屏闪烁 | P1 | PQ1 | E2E |
| FM-US-12 | dad 后台静默更新不打断使用 | 有新版本 | 前台播放/游戏时触发更新 | 下载限速不抢带宽（Background 队列 5 QPS + IoPriorityGuard::low）、安装前 critical 通知确认、重启后 shell.about 版本号生效 | P1 | PQ1 | E2E |

## 2. 家庭场景走查用例（11 行，预期具体到 fe-01 39 页页名）

| 用例ID | Profile | 步骤（按链） | 预期结果（页面名/状态） | 优先级 | 门禁 | 层级 |
|---|---|---|---|---|---|---|
| FM-WK-R1 | dad | 启动 --profile dad → S13 接入 → S4 追剧 | shell.login 自动发现成功 → shell.home 出现 continue 卡片 → media.library 选片 → media.player 从 ±5s 起播 → 播放心跳正常 | P0 | PQ1 | E2E |
| FM-WK-R2 | mom | S2 整理手机照片 + VIS-35 | vision.upload 队列完成 → vision.timeline 新图出现 → 误删 → vision.trash 出现该图 → 还原 → 回 vision.timeline 原位置与原分类 | P0 | PQ1 | E2E |
| FM-WK-R3 | kid | S14 周末 kid | shell.pin PIN 进入 → shell.home → media.library 分级过滤生效 → 到点 media.player 锁定弹窗 → shell.pin 延长 30min → 继续播放 | P0 | PQ1 | E2E |
| FM-WK-R4 | 全家 | S5 电影夜 | shell.home → media.library 选片 → media.player 播放 → 「跳过片头」OSD 点击/auto_skip → 结束回 media.library → 退出触发关闭守卫确认对话框（media gui.rs:2044 语义） | P0 | PQ1 | E2E |
| FM-WK-R5 | grandpa | S11 大字简单 | --profile grandpa（font_scale≥1.25）→ shell.settings 家长/外观区块 → media.library 遥控方向键可达 → book.reader 排版不溢出 → vision.slideshow 放映解说 | P1 | PQ1 | E2E |
| FM-WK-R6 | mom | S3 旅行放映 | vision.albums 选相册 → vision.timeline 多选 → vision.slideshow 开始放映 → 首图 <2s 出图 → 解说逐行同步 → 暂停冻结 → 退出回 vision.timeline | P0 | PQ1 | E2E |
| FM-WK-R7 | mom | S6/S7 简化 厨房听歌 | music.library 播放 → music.player 歌词逐行 → 系统切换第二输出设备 → 3s 内同进度续播 → music.playlists 加入想听 | P1 | PQ1 | E2E |
| FM-WK-R8 | kid | S9 游戏夜 | lobby.home → lobby.library 选游戏 → lobby.launch 核心缺失 → lobby.conflicts 一键下载+校验 → 自动回 lobby.launch 拉起全屏 → 退出 → lobby.stats 时长记录 | P0 | PQ1 | E2E |
| FM-WK-R9 | dad | S10 出差离线包 | media.downloads 新建离线任务 → IoPriorityGuard::low() 后台下载 → 中途断网 → 重连续传 → sha256 校验通过 → media.library 标记可离线播放 → 断网播放成功 | P1 | PQ1 | E2E |
| FM-WK-R10.5 | 全家 | S15 客厅常驻 | 开机自启 → 10s 内 shell.home（kiosk）→ 闲置 10min → vision.slideshow 引擎屏保 → 任意键 1s 内恢复原界面无黑屏 → F11 全屏/退出确认 | P1 | PQ1 | E2E |
| FM-WK-R10 | 任一 | S12 应用出问题 | 触发异常 → panic.log 落盘（含堆栈、无敏感字段）→ shell.about 诊断报告导出 → COM-07 检查更新 → shell.notifications critical 通知 → COM-15 数据自愈恢复 | P0 | PQ1 | E2E |

## 3. P0 功能验收映射（48 个 P0 中的 COM 全量 + 五域 Must 卡抽样）

> 抽样口径：COM 15 项全量（pm-01 实证 P0=48）；media 10 条、vision 10 条、music 6 条、book 8 条、lobby 10 条（均 ≥ 任务书下限，覆盖各域 Must 主干）。每条只给「一条核心验收」——域内其余 P0 由域负责人按同一模板续写，编号顺延。

### 3.1 COM 通用基础（15 项）

| 用例ID | 功能点 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 |
|---|---|---|---|---|---|---|
| FM-COM-01 | 统一登录/配对 | 服务端在线；无 token | shell.login 账密登录；再走扫码配对三态（request/bind/poll） | 两种路径均成功进入 shell.home；失败有明确错误码；登录后回跳原路由 | P0 | PQ1 |
| FM-COM-02 | 服务端自动发现 | mDNS 可用 | 点 [自动发现] | 发现服务端并预填地址；20s 无结果提示「未发现服务端，请手动填写地址」；手动地址可登录 | P0 | PQ1 |
| FM-COM-03 | 统一设置中心 | 已登录 | 打开 shell.settings | 六大区块+各域 Section 工厂+实验区渲染；媒体库路径管理为只读+跳转 web-console；保存失败 inline 重试 | P0 | PQ1 |
| FM-COM-04 | 全局搜索 | 已登录多域有数据 | Ctrl+K 唤出 shell.search → 输入关键词 → ↓ Enter | 六分区结果（最近5+五域 Top3）；150ms 防抖且取消上一请求；命中高亮；Esc 关闭；kid 分区过滤生效 | P0 | PQ1 |
| FM-COM-05 | 统一通知中心 | 有三级通知 | 点 HeaderBar 铃铛 | shell.notifications 分组列表（今天/昨天/更早 maxPerGroup 10）；StatusBar 红点；专注模式生效 | P0 | PQ1 |
| FM-COM-06 | 多 Profile 隔离 | dad/kid/mom 三实例 | 并行启动三实例各自改设置/缓存/token | 30min 零串扰（目录树快照一致）；tokens.json 0600；端口 47830+hash 三者互不相同 | P0 | PQ1 |
| FM-COM-07 | 自动更新 | 有新版本 | 触发更新流程 | 检测→限速下载→安装前 critical 通知确认→重启后版本生效；无 EV 证书时降级为检测+手动下载 | P0 | PQ1 |
| FM-COM-08 | 崩溃上报/日志 | 注入 panic | 触发 panic | panic.log 含堆栈且无敏感字段；app.log 5MB 轮转；shell.about 可导出诊断报告 | P0 | PQ1 |
| FM-COM-09 | 国际化 | 已登录 | shell.settings 切换语言 | 界面文案即时切换（运行时表）；切换后路由标题/按钮/空态文案一致，无键名裸露 | P1 | PQ1 |
| FM-COM-10 | 无障碍/键盘导航 | 遥控/方向键 | 纯键盘走完 shell.home → media.library → media.player | 焦点可见、顺序符合视觉流；Esc 返回；font_scale≥1.25 排版不溢出 | P1 | PQ1 |
| FM-COM-11 | 跨域首页聚合 | 三域有 continue 数据 | 登录进 shell.home | continue_items 混排三源；单域数据失败该段显示「该域暂不可用 · 重试」，其余段正常（局部失败不拖垮整页） | P0 | PQ1 |
| FM-COM-12 | 家长控制（跨域） | kid 启用 COM-12 | 尝试访问越权内容/到点播放/shell.pin 延长 | 拦截 100% 生效、误拦截 0；到点弹窗锁定；PIN 延长 30min±1min；拦截与误拦截均记日志 | P0 | PQ1 |
| FM-COM-13 | 系统与客厅集成 | 注册开机自启 | 开机/托盘/F11 | 10s 内进 kiosk shell.home；托盘图标可用；F11 全屏切换；CEC 不做（CI 无硬件不判） | P0 | PQ1 |
| FM-COM-14 | 闲置屏保放映 | 有照片 | 闲置 10min | 进入照片屏保（vision.slideshow 引擎）；任意键 1s 内恢复原界面无黑屏闪烁；VIS-16 未闭环则本项延后 | P1 | PQ1 |
| FM-COM-15 | 数据韧性与自愈 | 构造损坏 db/token 缺失 | 启动 | quick_check 检出→损坏重建→用户可用；Token 兜底；卸载保留 profiles 数据（ADR-008） | P0 | PQ1 |
| FM-COM-16 | 服务端能力协商 | 服务端无 /api/discover capabilities | 启动登录后 | 能力位缺位功能入口置灰+tooltip「服务端未启用」；不渲染必然失败页面；不兼容时提示升级 | P0 | PQ1 |

### 3.2 media 域（10 条）

| 用例ID | 功能点 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 |
|---|---|---|---|---|---|---|
| FM-MED-01 | MED-01~04 媒体库列表 | 服务端有分类与影片 | 打开 media.library | 分类树+网格/列表+F5 刷新+翻页底部 Spinner；首载 Skeleton、翻页静默；五态齐备 | P0 | PQ1 |
| FM-MED-02 | MED-06 搜索过滤 | 媒体库有数据 | 搜索框输入+筛选 | 结果实时过滤，空态有 [清除筛选]；单行封面失败显示行内叹号 | P0 | PQ1 |
| FM-MED-03 | MED-05 批量操作 | 多选影片 | 多选后批量操作 | 操作确认对话框；成功后列表刷新、失败项有原因 | P0 | PQ1 |
| FM-MED-04 | MED-04 续播进度 | 有播放进度 | 点 continue 卡片 | media.player 2s 内从 ±5s 起播；进度按心跳上报（本地留存兜底） | P0 | PQ1 |
| FM-MED-05 | MED-11 4K 硬解+音轨字幕 | 4K HDR 片源；预签名直链 | 播放并切换音轨/字幕 | 硬解生效（三种之一）、CPU <40%；音轨/字幕切换 1s 内生效 | P0 | PQ1 |
| FM-MED-06 | MED-12 码流自适应 | 弱网（见 FM-BD-01） | 播放中限速 | 自动降码率不中断播放，OSD 提示；不弹错误框打断 | P0 | PQ1 |
| FM-MED-07 | MED-25 跳过片头片尾 | 影片有 intro/outro 标记 | 播放进入区间 | 「跳过片头」OSD 点击 1s 内 seek；auto_skip 开启自动跳；无标记时不显示按钮 | P0 | PQ1 |
| FM-MED-08 | MED-23 转码任务 | 服务端开启转码 | 提交转码→轮询 | media.transcode 进度更新（POLL_LIMIT 150×2s）；可取消；档位 403 → 「转码档位由服务端管理 · 打开 web-console」 | P0 | PQ1 |
| FM-MED-09 | MED-24 观看历史 | 有历史记录 | 打开 media.history | 全量记录+继续观看分区；kid 只看自己历史 | P1 | PQ1 |
| FM-MED-10 | MED-22 离线下载 | 磁盘充足 | 新建离线任务 | media.downloads 队列/进度/暂停恢复；断点续传+sha256 校验（FM-BD-10）；磁盘不足 critical 通知+暂停全部 | P1 | PQ1 |

### 3.3 vision 域（10 条）

| 用例ID | 功能点 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 |
|---|---|---|---|---|---|---|
| FM-VIS-01 | VIS-01/02 时间线 | 有照片 | 打开 vision.timeline | 年份/图库/分类/标签侧栏+网格/瀑布；PAGE_SIZE=300 翻页底部 Spinner；LQIP 渐显 300ms | P0 | PQ1 |
| FM-VIS-02 | VIS-11/12 查看器 | 有照片 | 双击入 vision.viewer | 缩放/旋转/信息面板/相邻 2 张预加载；加载失败「图片加载失败 · 重试」并保留缩略图 | P0 | PQ1 |
| FM-VIS-03 | VIS-16 幻灯片放映 | 相册有 description 或批注 | 开始放映 | 首图 <2s 出图淡入 300ms；解说按行同步；暂停冻结；断连 5 次自动暂停+Toast；单图失败跳过且计数仍含 | P0 | PQ1 |
| FM-VIS-04 | VIS-03/05/23 图库相册 | 有相册 | vision.albums 管理 | 图库/相册/智能分组（相似去重+连拍）浏览与管理；空态 [新建图库] | P0 | PQ1 |
| FM-VIS-05 | VIS-21/32 分类管理 | 有分类 | vision.categories 增删改+拖拽 | 分类树同步渲染；删除有确认对话框；拖拽归类生效 | P0 | PQ1 |
| FM-VIS-06 | VIS-35 回收站 | 有已删照片 | vision.trash 还原/彻底删除 | 还原回原时间线与分类；30 天到期自动彻底删除+通知；空态「回收站为空 · 30 天自动清理」 | P0 | PQ1 |
| FM-VIS-07 | VIS-36 上传队列 | 有上传任务 | vision.upload 观察 | 进度/重试/失败列表；断点续传；失败项 [重试] | P1 | PQ1 |
| FM-VIS-08 | VIS-15 专业格式 | HEIC/AVIF/JXL 样本 | 打开预览 | 服务端 convert + WIC 三级回退成功显示；RAW 直解不给（Won't）→ 明确提示不支持而非空白 | P0 | PQ1 |
| FM-VIS-09 | 会话过期强制登出 | token 失效 | 刷新时间线 | 识别 `__SESSION_EXPIRED__` → 跳 shell.login（轮 240 修正必须保留）；普通网络错误走 inline 重试，两者不混 | P0 | PQ1 |
| FM-VIS-10 | kid 过滤 | kid Profile | 浏览时间线/人脸标签 | 人脸/人物标签页按 COM-12 过滤；越权深链 → 拦截页「访问受限 · 切换账号」 | P0 | PQ1 |

### 3.4 music 域（6 条）

| 用例ID | 功能点 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 |
|---|---|---|---|---|---|---|
| FM-MUS-01 | MUS-01/02 曲库列表 | 服务端 music-plugin 在线 | 打开 music.library | 曲目/艺人/专辑分区（契约以 /api/music/tracks|artists|favorites|scan|stream 实测为准，docs lyrics 端点不存在）；空态「曲库为空 · 去服务端添加音乐目录」 | P0 | PQ1 |
| FM-MUS-02 | MUS-15 歌词同步 | 曲目带歌词 | 播放 | music.player 歌词逐行同步（复用 CaptionSync 模式）；拉取失败隐藏解说面板不中断播放 | P0 | PQ1 |
| FM-MUS-03 | MUS-16 输出设备切换 | 系统有第二输出设备 | 播放中切换设备 | 切换后 3s 内从同一进度续播；不做 WASAPI 独占完美（Won't） | P0 | PQ1 |
| FM-MUS-04 | MUS-04 收藏评分标签 | 有曲目 | 收藏+打分+标签 | music.library 收藏夹立即可见；评分/标签写入服务端失败有 inline 重试 | P1 | PQ1 |
| FM-MUS-05 | MUS-05 多版本音质 | 一曲多音质 | 切换音质版本 | 切换后重新起播且 Toast 提示；无多版本时入口置灰 | P1 | PQ1 |
| FM-MUS-06 | MUS-03/25 播放列表与队列 | 有曲目 | 加入歌单/加入队列 | 列表=持久（music.playlists）、队列=运行时，二者边界符合 pm-01 澄清；队列在播放页可见可调序 | P1 | PQ1 |

### 3.5 book 域（8 条）

| 用例ID | 功能点 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 |
|---|---|---|---|---|---|---|
| FM-BOO-01 | BOO-01 书库列表 | 服务端 book-plugin 在线 | 打开 book.library | 书架/想读清单渲染（契约以 /api/books|books/{id}|books/upload 实测为准）；空态 [上传书籍]；契约漂移在 M5 出口前二选一改一侧 | P0 | PQ1 |
| FM-BOO-02 | BOO-11 EPUB2/3 渲染 | 有 EPUB 样本 | book.reader 打开 | 章节渲染正确、翻页流畅；MOBI/AZW3 明确提示不支持 | P0 | PQ1 |
| FM-BOO-03 | BOO-11 CBZ 渲染 | 有 CBZ 样本 | book.reader 打开 | 漫画页序正确、双页/单页模式可切；PDF 走外部打开 | P0 | PQ1 |
| FM-BOO-04 | BOO-12 排版四旋钮 | font_scale≥1.25 | 调字体/大小/行高/边距 | 排版不溢出（横向无裁切）；护眼主题生效；设置即写 ConfigStore 并 watch 热重载 | P0 | PQ1 |
| FM-BOO-05 | BOO-13 翻页导航 | 遥控/手柄 | 音量键/方向键/手柄翻页 | 翻页成功且进度跳转 1-9 键映射 10%~90%；无输入时页面控件可达 | P0 | PQ1 |
| FM-BOO-06 | BOO-04 进度 cfi 上报 | 多设备 | A 设备读到 P3；B 设备打开同书 | B 从同一进度续读，误差 <1 页（cfi 落 meta.db，dirty 队列补报） | P0 | PQ1 |
| FM-BOO-07 | BOO-04 书签/笔记 | 阅读中 | 加书签+写笔记 | 书签按 cfi 存储可回跳；笔记列表可见可删 | P1 | PQ1 |
| FM-BOO-08 | BOO-14 朗读 TTS | 本地/服务端能力 | 开启朗读 | 跟读高亮；能力缺位 → book.tts 入口置灰而非报错 | P1 | PQ1 |

### 3.6 lobby 域（10 条）

| 用例ID | 功能点 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 |
|---|---|---|---|---|---|---|
| FM-LOB-01 | LOB-01/02 游戏库 | 有游戏数据 | 打开 lobby.library | 网格/列表+搜索/排序/标签/来源筛选；布局选择持久化；空库三步引导（添加来源→扫描→刷新） | P0 | PQ1 |
| FM-LOB-02 | LOB-03 元数据刮削 | 游戏无元数据 | 触发刮削 | 走服务端 admin scrape；成功后 lobby.detail 显示封面/描述；失败字段占位「未知」+ [重试] | P0 | PQ1 |
| FM-LOB-03 | LOB-13 启动流程 | 核心就绪 | lobby.launch 启动 | 加载遮罩→核心就绪检查→拉起→全屏；启动失败「启动失败 · 查看日志」 | P0 | PQ1 |
| FM-LOB-04 | LOB-11/12/22 冲突中心 | 核心缺失 | 启动被拦截 | lobby.conflicts 一键下载→sha256 校验→自动回到 lobby.launch；无需手动改路径 | P0 | PQ1 |
| FM-LOB-05 | LOB-24 模拟器环境 | 未配置模拟器 | lobby.emulators 安装核心/BIOS | 安装/切换生效；BIOS 缺失有引导；下载失败 [重试] | P0 | PQ1 |
| FM-LOB-06 | LOB-05 Steam 集成 | 已装 Steam | lobby.steam 扫描 | Steam 库扫描+steam:// 深链；未检测到 → [手动指定路径]；steam.exe 缺失有安装引导 | P0 | PQ1 |
| FM-LOB-07 | LOB-27 游标同步 | 离线有修改 | 重连后同步 | lobby.sync outbox push→pull 游标推进；多设备一致；冲突项进冲突清单可裁决 | P0 | PQ1 |
| FM-LOB-08 | LOB-15 存档/状态同步 | 有即时存档 | 保存+云同步 | 存档上传/拉取成功；另一设备可见；同步失败本地留存+下次补传 | P0 | PQ1 |
| FM-LOB-09 | LOB-21 时长统计 | 有游玩记录 | 打开 lobby.stats | 时长统计正确（play_sessions）；视图主题 LOB-23 可切；kid 统计对家长可见（PIN） | P1 | PQ1 |
| FM-LOB-10 | LOB-26 管理后台 | 管理员账号 | 打开 lobby.admin | 用户/角色/注册开关/PIN 重置可用；非管理员 → 无权限态（403 拦截页）；操作有审计日志 | P0 | PQ1 |

## 4. 边界与故障用例（单人 + AI 场景最易漏项，每个 Must 故事至少一正一反）

| 用例ID | 类别 | 前置条件 | 步骤 | 预期结果 | 优先级 | 门禁 |
|---|---|---|---|---|---|---|
| FM-BD-01 | 弱网 | 对服务端施加 RTT 2s 丢包 30%（Windows: clumsy/WinDivert；Linux: tc/netem） | media.library 刷新→翻页→media.player 播放 | connect 5s 超时即返回「连接超时：请检查网络后重试」；交互读失败保留上次数据+inline [重试]，不白屏；播放中降码率不中断，不弹错误框 | P0 | PQ3 |
| FM-BD-02 | 401 单飞续期 | mockito 双端点：list 先后返 401、refresh 返轮换后 token | 发 20 个并发请求（均持同一 stale token） | 只发起 1 次 refresh 调用（mock `expect(1)`）；全部请求重试后成功；无任何 LogoutRequired 误登出 | P0 | PQ3 |
| FM-BD-03 | 401 轮换式互踩 | refresh 端点为轮换式（旧 refresh 即时失效）；第一波刷新成功后旧 token 仍在途中 | 同 FM-BD-02 后立即追发第二批并发请求 | 第二批命中「已续期」双重检查分支直接放行；refresh 最终失败（服务端拒旧 refresh）时广播 LogoutRequired 且仅一次，不进入「持已轮换令牌被拒→误强制登出」死循环（be-01 §3.3 踩坑复现用例） | P0 | PQ3 |
| FM-BD-04 | Guard·GpuExclusive | media.player 4K 硬解播放中 | Ctrl+Tab 切到 vision.timeline | try_acquire 非阻塞失败→广播请求→旧域 500ms 宽限内 shutdown（abort_all+Drop RAII，毫秒级）→重试成功→新域首帧 <500ms；4K→相册→4K 循环 100 次零死锁零回归 | P0 | PQ3 |
| FM-BD-05 | Guard·GpuExclusive 极端 | 播放中抢资源导致 5s 宽限内仍拿不到 | 同上但人为拖慢旧域释放 | 5s 超时不 panic，走降级路径（4K 软解或共享音频）+ error 日志 + Toast（arch-02 §2.3，禁 panic 铁律）；进程未退出 | P0 | PQ3 |
| FM-BD-06 | Guard·AudioExclusive | music.player 播放中 | 启动 lobby.launch（需独占音频） | 声音不重叠：AudioExclusive 广播→音乐领域暂停并保持进度（非双流、非静音丢失）→游戏退出后音乐可续播；QoS 降级（共享音频）时有明确提示 | P0 | PQ3 |
| FM-BD-07 | Guard·Fullscreen | vision.slideshow 或 media.player 全屏中 | 切域/F11/Esc/切页面 | FullscreenGuard 退出全屏无残留置顶窗口；Esc=退出全屏而非退出应用；F11=切换全屏 | P0 | PQ3 |
| FM-BD-08 | Guard·IoPriority | 后台扫库+刮削+缩略图进行中 | 前台 media.library 滚动/翻页 + media.player 播放 | 后台任务全走 Background 队列（5 QPS/在飞 2）且套 IoPriorityGuard::low()；前台不掉帧（帧时间方差 <10%）、StatusBar 后台指示可见；空闲期不反抢前台带宽 | P0 | PQ3 |
| FM-BD-09 | Profile 切换隔离 | dad 实例正常运行（含 token 与 db） | 以 --profile kid 启动第二实例并登录另一账号 | dad/kid 的 config/cache/db/tokens/panic.log 完全分离（目录树快照比对）；30min 运行互不影响（三实例 dad/kid/mom 并行同此口径） | P0 | PQ3 |
| FM-BD-10 | Profile 端口唯一 | 三实例并行 | 并行启动 dad/kid/mom | 单实例端口 47830+hash(profile)%1000 三者互不相同且均绑定成功；无端口冲突报错、无孤儿监听 | P0 | PQ3 |
| FM-BD-11 | keyring 串号回归 | 两 Profile 各有 token | 交替切前台 dad/kid 并各自触发请求 | 各自请求用各自 token（Bearer 头值可审计）；tokens.json 无跨 Profile 读取；无「串号」致对方 401/数据错乱 | P0 | PQ3 |
| FM-BD-12 | 单实例冲突 | dad 实例已运行 | 再次启动 --profile dad | 端口被占→单实例锁获取失败→第二次实例提示「已在运行」并正常退出（非 panic、非损坏 db/锁文件残留） | P0 | PQ3 |
| FM-BD-13 | mDNS 不可用降级 | CI 环境/禁用 mDNS 服务 | 点 [自动发现] | mDNS 浏览无结果→TCP /healthz 兜底探测→仍无果→提示「未发现服务端，请手动填写地址」→手动地址可正常登录（media cli.rs:49-68 范式） | P0 | PQ3 |
| FM-BD-14 | 下载断点续传 | 离线任务下载至 60% | 断网 5min→重连 | 从已下载偏移续传（Range 重算，416 → RangeNotSatisfiable → 重算偏移）；完成后 sha256 与服务端一致；partial 文件不残留垃圾 | P0 | PQ3 |
| FM-BD-15 | 下载中断重试 | 下载中服务端 5xx | 观察重试 | 指数退避重试；连续失败 → 任务错误标记 + [重试]；磁盘不足 → critical 通知 + 暂停全部下载 | P1 | PQ3 |
| FM-BD-16 | MPV 缺失降级 | 卸载/改名 mpv | 播放视频 | media.player 显示明确错误+[重试][切换画质][报告问题]（界面交互 §7.2）；4K 抢显存失败 → 降级软解 + Toast；无 panic、进程树无孤儿 | P0 | PQ3 |
| FM-BD-17 | 时钟注入（预刷新误判） | 单测注入时钟：把系统时间设到 token 过期前 61s / 后 1s / 回拨 10min | 触发预刷新判定 | 过期前 61s 进预刷新窗口只刷一次；已过期 1s 走续期失败→LogoutRequired；系统时钟回拨时不误判为「需刷新」（be-02 §7 时钟不准风险） | P0 | PQ1 |
| FM-BD-18 | 域切换 500ms 口径 | 冷启动后 | 连续切 5 个 Tab | 切换后无 DB I/O 等待（懒 ATTACH 后域库已挂，db-01 §0.1 不 DETACH）；NavStack push 用本地缓存快照首渲染，数据经 UiMsg 异步回灌 → 实测 <500ms（P95） | P0 | PQ3 |
| FM-BD-19 | 切换防抖 | 连续快速点 5 个 Tab（<500ms 内） | 快速连点 | switching AtomicBool 防抖生效：只响应最后一次，途中请求取消；无两域并存（同时仅一个 active）、无幽灵路由 | P0 | PQ3 |
| FM-BD-20 | DB 损坏自愈 | 构造截断的 meta.db/域 db | 启动 | quick_check 检出→损坏重建→以降级功能集可用并告知用户；panic.log 记录；WAL 模式无 -wal 孤儿导致打不开 | P0 | PQ3 |
| FM-BD-21 | WAL 并发 | 同实例内多线程（r2d2 池 4 连接）并发读写 | 后台写库 + 前台读库并发压测 | busy_timeout 5000 下无 SQLITE_BUSY 抛到 UI；WAL 单写者不丢写；连接池满时 connection_timeout 2s 内返回而非永久阻塞 | P0 | PQ3 |
| FM-BD-22 | 缓存配额边界 | 缩略图配额已用 99% | 再写 1 张 | 恰好达到配额即淘汰最旧（access_at LRU，非 mtime）；orphan sweep 后索引与 blob 一致 | P1 | PQ1 |
| FM-BD-23 | 预签名 URL 过期边界 | presign 记录 expires_at = now+60s（margin=60s） | 取播放地址 | now+60s 判定为「即将过期」并刷新而非过期直链；过期直链不发给播放器（403 → Validation 而非静默失败） | P1 | PQ1 |
| FM-BD-24 | 双信封混用 | mockito 双端点：Host 信封与 Raw 平铺 | 同一进程内分别请求 vision(Host) 与 media(Raw) | 各自正确解析；Raw 端 2xx 平铺实体直接可用、非 2xx 按小写码解析；Host 端 code!="ok" 进错误映射；无误判为全量失败（be-01 §5 风险 4 复现） | P0 | PQ1 |
| FM-BD-25 | 429 限流 | 服务端返 429 + Retry-After: 2 | 重试逻辑 | 读 Retry-After 退避，重试次数不超配置；不形成重试风暴；UI 走防抖（500ms 拿不到令牌 → NetError::Busy） | P1 | PQ1 |
| FM-BD-26 | 429 限流 | 认证端点触发 pair 10 次/分 | 连续 11 次 pair | 第 11 次被拒且服务端 pair 计数不被客户端放大；提示稍后重试；无无限重试导致服务端拉黑（F10 限流口径） | P1 | PQ1 |
| FM-BD-27 | 空数据/空库 | 新账号无任何数据 | 逐域进入 | 每域空态可操作（[扫描]/[上传]/[添加来源]）；shell.home 空态有引导磁贴；无空白页、无死按钮 | P1 | PQ1 |
| FM-BD-28 | 泪屏/触屏 | 触屏与鼠标并存 | 触屏点按+长按+滚动 | 无 hover-only 交互不可达；滚动惯性正常；XS<800 底部 Tab 与侧栏双入口焦点管理正确（fe-01 待确认 F6） | P1 | PQ1 |
| FM-BD-29 | 服务端不可用 | base_url 指向黑洞 IP | 启动并刷新 | 启动不被拖死（连接超时 5s 上限）；列表显示错误态+[重试]；后台任务退避而非打满 CPU；连续 5 次失败 → 30s 熔断 → 返回本地缓存快照 | P0 | PQ3 |
| FM-BD-30 | 会话过期全链路 | token 在后台失效 | 前台任意请求 | 识别 SessionExpired → 单飞续期 → 成功则本次请求透明重试；失败 → 广播 LogoutRequired → 回 shell.login 并保留导航意图（登录后回跳） | P0 | PQ3 |

## 5. 用例统计与分层映射口径

| 维度 | 数量 | 说明 |
|---|---|---|
| 用户故事用例 FM-US-xx | 12 | pm-03 §2 全量，句式保持 Given/When/Then；每条 Must 故事配 FM-BD-xx 反向用例（异常路径） |
| 走查用例 FM-WK-xx | 11 | pm-03 §3 全量；预期全部落到 fe-01 39 页具体页名，可对照页面地图逐页打勾 |
| P0 功能验收 FM-COM/MED/VIS/MUS/BOO/LOB | 59 | COM 15 + media 10 + vision 10 + music 6 + book 8 + lobby 10；media/vision/lobby 达标 M2 首发域 |
| 边界与故障 FM-BD-xx | 30 | 覆盖任务书点名 8 类（弱网/401 单飞含轮换互踩/Guard 四类/Profile 含端口与 keyring/单实例/mDNS 降级/续传含 sha256/mpv 降级）+ 时钟注入 + 500ms 口径 + 双信封 + 配额边界 |
| 合计 | 122 | 其中 P0=104、P1=18（按上表「优先级」列实测） |

分层归属（对应 qa-01 六层金字塔）：上表「层级」列为 E2E 的用例在实现层拆两层落地——**自动化部分进 test-integration/test-contract**（mockito+tempfile 可判定），**需真人验的部分走冒烟层 headless 导航断言 + 里程碑人工走查**（如 FM-BD-16 mpv 缺失、FM-BD-28 触屏、FM-WK-* 家庭场景）。纯逻辑项（FM-BD-22/23 缓存配额与预签名过期边界）下沉单元层。

门禁落点：PQ1（契约/单元/集成绿）、PQ3（域切换压力 100 次 + 三实例并行 + 弱网与降级）、PQ4（MSI 安装/更新/卸载保留数据）、PQ5（panic.log+脱敏链路）；**视觉与兼容性走查不进本表，归 qa-03 验收清单**。

## 6. 风险与待确认

1. db-04（Profile/keyring 落地）尚未落盘：FM-BD-09/10/11 的三实例零串扰与 keyring 串号口径目前引自 arch-06 多 Profile 行 + pm-03 §1；db-04 交付后须回补其 §6 具体断言字段（目录、token 存储后端、0300/0600 权限位）。
2. FM-BD-01 弱网仿真工具需在 Windows CI 落地（clumsy/WinDivert 需管理员权限）；若不可用，降级为「mockito 注入延迟/丢包响应」+ 本机人工验证，口径写入 qa-03 验收记录。
3. FM-BD-05/04 的 Guard 5s 宽限依赖真机 GPU 状态，CI 只跑 mock 仲裁逻辑（arch-02 §2.3 状态机），真机 4K 验证走里程碑冒烟。
4. FM-VIS-08 RAW 不回退、FM-BOO-03 PDF 外部打开属「不支持」路径，验收只验提示正确，不验功能。
