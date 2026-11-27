# pm-01 功能点梳理结论（docs 107 项逐域）

> 依据：docs/ 全量实读（152 篇 md）+ 实跑 check_docs.py / audit_trace.py + 对照 hermitix-media / vision / lobby / htpc-server 源码。
> 机器事实：detail 卡 107 = COM 15 + MED 23 + VIS 22 + MUS 16 + BOO 16 + LOB 15（check_docs.py domain_counts 一致）。
> **优先级更正**：audit_trace.py 与人工枚举均为 **P0=48 / P1=44 / P2=15**；docs 功能点索引 §3 矩阵与终审材料写的 46/42/19 为过期值（P0 集合据此多算 2 项、P1/P2 失真），排期与首发范围必须以 48/44/15 重算。
> 图例：结论 = 保留/合并/拆分/裁剪/新增/延后；MoSCoW 列于括号内（Must/Should/Could/Won't），「原 P」= docs L0 表优先级。

## 通用基础 COM（15）

| 编号 | 结论 | MoSCoW（原 P） | 理由 / 冲突依据 |
|---|---|---|---|
| COM-01 统一登录/配对登录 | 保留 | Must（P0） | 已在 media 实现（src/qr.rs + auth.rs）。冲突：lobby 有「首用户=管理员 + 管理员开关注册」语义（备份/旧项目-20261127/hermitix-lobby/README.md），docs COM-01 未含注册/授权流程 → 规格缺口 |
| COM-02 服务端自动发现 | 保留（修文档） | Must（P0） | S1 冲突：融合方案 §3.2 写 `_hermitix-htpc._tcp.local.`；服务端 DiscoveryAnnouncement.java 与 media src/discovery.rs 实为 `_hermitix._tcp.local.`；lobby crates/hermit-client/src/discovery.rs 实为 `_hermitix-lobby._tcp.local.` → 三套并存 |
| COM-03 统一设置中心 | 保留 | Must（P0） | 媒体库路径管理归属服务端 web-console（需求走查 §1 分类修正 2），客户端仅跳转+只读 |
| COM-04 全局搜索 | 保留 | Should（P1） | lobby 已有 Ctrl+K 实现（apps/desktop）可复用；依赖各域 search_items |
| COM-05 统一通知中心 | 保留 | Should（P1） | 交接点 6 DTO 已定义 |
| COM-06 多Profile隔离 | 保留 | Must（P0） | 硬指标：dad/kid/mom 三实例并行 30min 零串扰（执行计划 PROF-02） |
| COM-07 自动更新 | 保留（分阶段） | Must 检测/ Could 自动安装（P0） | 依赖 EV 证书 + CDN（发布流程 §1.2）；无证书时 M3 降级为检测+手动下载 |
| COM-08 崩溃上报/日志 | 保留 | Must（P0） | 三客户端均已有 panic 落盘先例 |
| COM-09 国际化 | 保留 | Could（P2） | media/vision 已有 i18n.rs 资产 |
| COM-10 无障碍/键盘导航 | 保留（升） | Should（原 P2） | 客厅输入=遥控/方向键，是 HTPC 基础能力而非增值；R5 爷爷场景直接依赖 |
| COM-11 跨域首页聚合 | 保留 | Must（P0） | R1 第一屏、交接点 5.5 需 DomainLifecycle::continue_items。矛盾：执行计划排到 W3-D5 却自称「P0→纳入 stable 首发」→ 排期与优先级打架 |
| COM-12 家长控制（跨域） | 保留（提前） | Should→M3 提前 | R3 kid 场景唯一支撑；横切各域查询层钩子；MED-08 降为其视频领域投影（需求走查分类修正 1） |
| COM-13 系统与客厅集成 | 拆分 | Must:kiosk/开机自启/托盘；Could:CEC；Could:电源联动 | ADR-008 已定技术路径；CEC 需硬件，CI 不可验（无硬件零影响） |
| COM-14 闲置屏保放映 | 保留 | Could（P1） | 复用 VIS-16 引擎（COM-13-14 任务卡明示依赖 VIS-16）；VIS-16 未闭环则屏保延后 |
| COM-15 数据韧性与自愈 | 保留 | Should（P1） | 成本低（SQLite quick_check/损坏重建/Token 兜底）；与 ADR-008「卸载保留数据」绑定 |

## 视频领域 MED（23）——media 客户端已实现大头

| 编号 | 结论 | MoSCoW（原 P） | 理由 |
|---|---|---|---|
| MED-01/02/03/04 | 保留 | Must（P0） | 已实现，迁移复用（src/library.rs/api_client.rs） |
| MED-05/06/15/16/18 | 保留 | Should（P1） | 已部分实现 |
| MED-07 智能推荐 | 裁剪 | Won't（P2） | 单人团队无推荐算法资源；COM-11 用规则排序（最近/继续）替代；需求走查 Memories 亦定 P2 区块 |
| MED-08 家长控制/分级 | 合并→COM-12 | 投影（P1） | 需求走查 §3 分类修正 1 |
| MED-11/12/13/14/21 | 保留 | Must（P0） | 硬解/自适应/字幕/音轨/转码均已实现 |
| MED-17 投屏/远程播放 | 拆分 | Should→降 Could（P1） | DLNA(SSDP) 已有 MEDIA-09 雏形；AirPlay/Cast 需第三方协议栈，单人不可维护 |
| MED-22 离线下载 | 保留 | Should（P1） | 复用 DownloadEngine（流程U） |
| MED-23 转码档位管理 | 保留 | Could（P2） | 待确认：服务端已有 /api/transcode/profiles(+{id}) CRUD，与「档位归服务端」口径需裁决 |
| MED-24 观看历史页 | 保留 | Should（P1） | 服务端已有 /api/playback/history |
| MED-25 跳过片头片尾 | 保留（升 Must） | Must（P1） | R4 步3；依赖服务端章节标记，无则降级为手动书签跳转（MED-15） |
| MED-26 播放队列管理 | 保留 | Could（P2） | — |
| MED-27 进度条悬停预览缩略图 | 保留 | Could（P2） | 依赖 ffmpeg sprite+VTT 生成，服务端现状未知【待确认】 |

## 图片领域 VIS（22）——vision 已实现核心；VIS-16 是唯一完整详设卡（2461 字符 + 流程W + 2.3a/2.3b）

| 编号 | 结论 | MoSCoW（原 P） | 理由 |
|---|---|---|---|
| VIS-01/02/05/11/12/21/23/31/32 | 保留 | Must（P0） | 已实现 |
| VIS-15 RAW/HEIC/专业格式 | 拆分 | Must:HEIC/AVIF/JXL（服务端 convert + WIC 三级回退已实现）；Could:RAW 直解 | 原卡一行列 9 类格式；RAW 需 libraw 级链路，P0 不可达 |
| VIS-03 智能分组 | 拆分 | Must:相似去重+连拍；Could:人脸聚类并入 VIS-33 | 卡内含 8 类分组（人脸/相似/连拍/全景/HDR/动图/截图/文档），AI 代理无法独立完成 |
| VIS-16 幻灯片放映 | 保留（升 Must） | Must（P1） | S3/R6/R5 家庭场景核心 + COM-14 依赖。S1：服务端 vision-plugin 无 captions/slideshow-config 端点 → MVP 必须客户端兜底（直接读 /api/vision/photo/{id} 的 description/annotations），服务端端点列 M4+ |
| VIS-22 绘制标记 / VIS-24 格式转换 | 保留 | Should（P1） | 服务端 convert 端点已存在 |
| VIS-33 人脸识别/人物管理 | 保留 | Could（P1） | 本地检测/聚类模型部署成本高；MVP 用 VIS-31 已含的「人脸区域/人物标签」EXIF |
| VIS-04 地图/地理位置 | 保留 | Could（P1） | 地图瓦片=外网数据源，与家庭内网边界冲突；建议仅保留 GPS EXIF 展示 |
| VIS-13 色彩管理 | 保留 | Could（P1） | ICC/lcms 集成成本 |
| VIS-14 直方图/波形/向量示波器 | 裁剪 | Won't（P2） | 专业影像工具，家庭场景无需求（过度设计） |
| VIS-34 版本控制/分支 | 裁剪 | Won't（P2） | DAM 概念；保留撤销重做即可 |
| VIS-35 回收站与恢复 | 保留（升 Must） | Must（P1） | R2 步5 误删；家庭数据安全底线；实现=软删 deleted_at + 30 天页。待确认：服务端删除语义是否硬删 |
| VIS-36 上传队列管理 | 保留 | Should（P1） | 上传主体在服务端（流程J），客户端为进度/重试页 |
| VIS-37 放映背景音乐 | 保留 | Could（P2） | 依赖 MUS 引擎（M4+） |

## 音乐领域 MUS（16）——服务端 music-plugin 已存在（20 文件/1449 行）；契约不符（S1）

| 编号 | 结论 | MoSCoW（原 P） | 理由 |
|---|---|---|---|
| MUS-01/02/03 | 保留（契约基线化） | Must（P0） | 服务端实为 /api/music/tracks|artists|artists/{id}/albums|playlists|favorites|scan|track/{id}/stream；docs §2.4 的 /api/music/tracks/{id}/lyrics 服务端不存在 |
| MUS-15 歌词/同步 | 保留 | Must（P0） | R7 跟唱；复用 VIS-16 CaptionSync 模式（模式复用≠crate 依赖） |
| MUS-04 收藏评分标签 / MUS-05 多版本音质 | 保留 | Should（P1） | 服务端已有 /api/music/favorites |
| MUS-16 输出设备/独占/流式 | 拆分 | Should:设备切换（R7 步3）；Won't:WASAPI 独占位完美 | 独占模式调试成本极高 |
| MUS-11 无缝播放/淡入淡出 | 保留 | Could（原 P0 过高） | 先保证「能播+歌词+队列」 |
| MUS-12 高精度音频引擎 32/64bit float | 裁剪（本期） | Won't（原 P0） | 客厅场景 44.1k/16bit 已足；与家庭定位错配【需产品主人裁决】 |
| MUS-13 DSP/均衡器 / MUS-14 可视化 | 保留 | Could（P1） | — |
| MUS-21 电台/推荐/混音 | 裁剪 | Won't（P1） | Last.fm/ListenBrainz=外网服务，违反需求走查 §5 排除边界 |
| MUS-22 艺人/专辑详情 | 保留 | Should（P1） | 服务端已有 artists/albums 端点 |
| MUS-23 听歌统计/年报 | 保留 | Could（P2） | — |
| MUS-24 社交/协作/分享 | 裁剪+拆分 | Won't:关注/分享链接/Scrobble；Should（并入 MUS-03）:家庭内共听/共建歌单 | S1 自相矛盾：与需求走查 §5「社交广播类一律不引入」直接冲突，须立即裁决 |
| MUS-25 播放队列管理 | 保留（升） | Should（P2） | 运行时队列是播放基本能力，Navidrome 对称 |

## 书籍领域 BOO（16）——服务端 book-plugin 13 文件/903 行（薄）；契约路径完全不符（S1）

| 编号 | 结论 | MoSCoW（原 P） | 理由 |
|---|---|---|---|
| BOO-04 阅读进度/书签/笔记 | 保留 | Must（P0） | cfi 多设备同步（流程O） |
| BOO-11 多格式渲染 | 拆分 | Must:EPUB2/3+CBZ；Could:PDF；Could:TXT/HTML/MD；Won't:MOBI/AZW3 | 一行列 9 格式不可验收；MOBI/AZW3 专有格式成本高 |
| BOO-12 排版/字体/主题 | 保留 | Must（P0） | 护眼/大字=R5/S8；font_scale 已有（组件库 §36、架构设计 §146） |
| BOO-13 翻页/导航 | 保留 | Must（P0） | 含音量键/手柄=客厅输入 |
| BOO-01 书库浏览 / BOO-02 元数据刮削 | 保留（契约基线化） | Should（原 P0 过高） | 服务端 /api/books|books/{id}|books/upload 与文档 /api/book/items/* 完全不符；刮削源 Douban/Calibre=外网【待确认】 |
| BOO-14 阅读辅助 | 拆分 | Should:TTS 朗读（R8）；Could:词典/翻译/生词本（外网依赖） | — |
| BOO-21 有声书播放 | 保留 | Should（P1） | 复用音频栈 |
| BOO-24 阅读统计与想读清单 | 拆分 | Should:想读清单；Could:统计 | 想读低成本高感知 |
| BOO-25 离线下载 | 保留 | Should（P1） | 复用 DownloadEngine |
| BOO-03 系列文集 / BOO-15 漫画 / BOO-16 注释手写 / BOO-22 电子书+有声书同步 | 保留 | Could（P1） | BOO-22 Whispersync 双向同步实现复杂（交接点 4） |
| BOO-05 OCR/全文搜索 | 延后 | Could→M6（P1） | 多语言 OCR 引擎+索引成本高，服务端无端点 |
| BOO-23 语音朗读生成 | 裁剪 | Won't（P2） | Edge TTS=外网违反边界；离线 Piper 模型 60MB+；产品定位是播放管理不是 TTS 生成器 |

## 游戏领域 LOB（15）——lobby 已有 20k 行/9 crates/使用 sqlx；docs 域接口契约只有一句话（S1）

| 编号 | 结论 | MoSCoW（原 P） | 理由 |
|---|---|---|---|
| LOB-01/02/03 | 保留 | Must（P0） | 已实现（hermit-scanner/hermit-metadata）；刮削源 ScreenScraper/IGDB=外网、实际走服务端 admin scrape【待确认】 |
| LOB-05 Steam 平台集成 | 拆分 | Must:Steam 库扫描+steam:// 深链（hermit-steam 已实现）；Could:成就（Steam Web API=外网）；裁剪「云同步」 | 「Steam 云同步」越界——Steam 云归 Steam 客户端 |
| LOB-11/12/13/15/22/24 | 保留 | Must（P0/P1） | 均已实现（hermit-emulator/可插拔 backend/冲突中心） |
| LOB-04 多版本/补丁/修改器 | 保留 | Could（P1） | 现状以 ROM+核心为主 |
| LOB-14 画面增强 | 保留 | Could（P1） | 并入 LOB-07 任务卡的选项位 |
| LOB-15 存档/状态/重播 | 拆分 | Must:即时存档+云同步（hermit-sync 已有）；Could:重播/TAS | — |
| LOB-16 网络联机/远程畅玩 | 裁剪 | Won't（P2） | Sunshine/Moonlight/Parsec/NAT穿透：外部依赖+网络暴露+单人不可维护；R8 未覆盖此场景 |
| LOB-21 统计/成就/排行 | 拆分 | Should:时长统计（stats_page 已有）+视图主题 LOB-23；Could:成就；Won't:好友排行 | 好友排行=社交外联 |
| LOB-23 自定义视图/主题 | 保留 | Should（P1） | 已有 theme.rs |
| LOB-24 模拟器环境管理 | 保留 | Must（P1） | R8 步2；与 LOB-22 联动 |
| LOB-25 目录中心/包管理 | 新增（顺延编号） | Should→M5 | lobby 已有 /api/catalog/* + ADR-011 Package Registry；docs 无此功能点 → 不新增即「迁移=功能回退」 |
| LOB-26 管理后台（用户/角色/注册开关） | 新增 | Should | 已有 /api/admin/users/*/role/disabled/reset-password；多家庭用户管理必需（薄） |
| LOB-27 游标同步/outbox | 新增 | Must | 已有 /api/sync/pull|push + hermit-sync；离线与多设备一致的地基 |
| LOB-28 截图/录制 | 新增 | Could | 界面交互 §2.7 有 F12/F10 规格但无功能点条目 |

## 其他域交叉新增/合并

| 编号 | 结论 | 理由 |
|---|---|---|
| COM-16 服务端能力协商 | 新增（并入 COM-02 亦可） | 融合方案 §9「启动时 /api/discover 获取能力集，不兼容提示升级」；media/vision/lobby 端口不同（8080/8082）→ 多服务端并存需能力探测 |

## 重复 / 冲突 / 不可实现 / 过度设计 速查（重点）

| 类型 | 项 | 说明 |
|---|---|---|
| 重复 | MED-08 ↔ COM-12 | 已由需求走查分类修正 1 处理（MED-08 保留为投影卡） |
| 重复 | VIS-03 人脸聚类 ⊂ VIS-33 | 拆分 VIS-03，人脸归 VIS-33 |
| 重复 | MED-26/MUS-25 队列 vs MUS-03 播放列表 | 需求走查已澄清：列表=持久、队列=运行时，不合并 |
| 重复 | MED-24 历史页 vs COM-11 续播卡片 | 边界：首页=继续项，历史=全量记录（含统计） |
| 重复实现风险 | LOB-15 云同步 vs hermit-sync 已有同步 | 迁移时须合并而非重写 |
| 横切重复 | COM-15 数据韧性 vs 各域「损坏重建」 | 每域重写即重复造轮子 |
| 冲突(S1) | MUS-24 社交分享 vs 需求走查 §5 排除边界 | 必须裁决 |
| 冲突(S1) | MUS-21/BOO-23/VIS-04/LOB-05 成就 = 外网服务 vs 家庭内网定位 | 需产品主人出「外联白名单」 |
| 过度设计 | VIS-14 向量示波器、VIS-34 照片分支版控、架构设计 §13.1 WASM 插件域、BOO-23 TTS 生成 | 家庭场景不需要 / 无第三方插件生态 |
| 不可实现(P0 口径) | VIS-15 RAW 直解、BOO-11 九格式、LOB-16 远程畅玩 | 原 P0/P1 卡粒度过宽，单人+AI 无法在单迭代交付 |
| 命名混淆 | hermitix-music（域 crate）vs hermitix-muse（已排除项目）vs 空目录 hermitix-music/ | 融合方案 §1.1/§10 已排除 muse，但目录名与域 crate 同名，易误迁【待确认】 |
