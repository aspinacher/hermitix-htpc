# 代码目录与文件布局 · 卷 2（§4 六域 crate 模块树 / §5 app 壳 / §6 xtask）

> 母册：代码目录与文件布局.md（卷 1）。

## 4. 六个业务域 + 办公域 crate 模块树

### 4.1 hermitix-media（媒体域，6 页）

| src/ 模块 | 页面（路由） | 功能点 | 契约/表锚点 |
|---|---|---|---|
| `lib.rs`、`library.rs`（分类树/海报墙/列表/筛选/批量） | 媒体库 `media.library` | MED-01/03 | 04 §4.1 media 组；03 §4.1 media.db items |
| `detail.rs`（元数据/收藏/标记/多版本/分集/章节/书签） | 媒体详情 `media.detail` | MED-05/06/15 | 同上 |
| `player.rs`（mpv 外挂+OSD 倍速/跳片头/字幕/转码态/投屏入口） | 播放器 `media.player` | MED-11~14/21/25/28 | playback 端点组 |
| `transcode.rs`（提交/进度/取消/档位只读） | 转码任务 `media.transcode` | MED-21/23（Q4 已终签：服务端 CRUD 只读） | transcode 端点组 |
| `history.rs`（全量记录+继续观看） | 观看历史 `media.history` | MED-24 | playback 复合键 |
| `downloads.rs`（队列/进度/暂停恢复/限速） | 离线下载 `media.downloads` | MED-22 | net::download（禁第二套引擎同 lobby 纪律） |
| `guard.rs`（GPU/Audio Guard 接线） | — | — | core::guard |

### 4.2 hermitix-vision（图片域，7 页）

| src/ 模块 | 页面（路由） | 功能点 | 契约/表锚点 |
|---|---|---|---|
| `lib.rs`、`timeline.rs`（年月分组网格/筛选/多选批量） | 时间线 `vision.timeline` | VIS-01/02/23 | 04 §4.2 vision 组（45 路由）；03 §4.2 vision.db |
| `viewer.rs`（缩放/平移/旋转/批注/信息面板） | 查看器 `vision.viewer` | VIS-11/12/21/22 | annotations 端点族 |
| `slideshow.rs`（沉浸放映+歌词式解说+配置抽屉，COM-14 屏保复用） | 幻灯片放映 `vision.slideshow` | VIS-16 | captions（M4+ 服务端/M3 兜底，Q7 已终签） |
| `albums.rs`（相册/智能分组/连拍浏览与管理） | 图库相册 `vision.albums` | VIS-03/05 | gallery 目录分类组 |
| `categories.rs`（分类树增删改+打标） | 分类管理 `vision.categories` | VIS-21/32 | categories 端点组 |
| `trash.rs`（30 天软删/单张+批量还原/到期通知） | 回收站 `vision.trash` | VIS-35 | 硬删实证→客户端本地镜像兜底（D-VIS-01 已裁） |
| `upload.rs`（进度/暂停/失败重试/断点续传） | 上传队列 `vision.upload` | VIS-36 | upload raw+?filename |

### 4.3 hermitix-music（音乐域，3 页，experiment beta）

| src/ 模块 | 页面（路由） | 功能点 | 契约/表锚点 |
|---|---|---|---|
| `lib.rs`、`library.rs`（曲目/艺人/专辑/歌单/收藏） | 曲库 `music.library` | MUS-01/03/04 | 04 §4.3 music 组（15 行=14+MUS-15 gap）；03 §4.3 music.db 11 表 |
| `player.rs`（迷你条+全屏歌词+设备切换） | 音乐播放器 `music.player` | MUS-15/16 | stream 预签名（D-MUS-01 属主过滤缺） |
| `playlists.rs`（持久歌单增删排序+运行时队列） | 歌单 `music.playlists` | MUS-03/25 | playlists/playlist_tracks/play_queues（D-MUS-03 可重复入队镜像容纳） |

### 4.4 hermitix-book（书籍域，3 页，experiment beta）

| src/ 模块 | 页面（路由） | 功能点 | 契约/表锚点 |
|---|---|---|---|
| `lib.rs`、`library.rs`（书架/作者/系列+想读清单） | 书库 `book.library` | BOO-01/24 | 04 §4.4 book 组（6 路由）；03 §4.4 book.db 6 表 |
| `reader.rs`（EPUB/CBZ 渲染+排版四旋钮+书签笔记） | 阅读器 `book.reader` | BOO-04/11/12/13 | read presign；cfi/annotations（planned 12 端点族本地累积） |
| `tts.rs`（当前页高亮跟读，播放非生成） | 朗读 `book.tts` | BOO-14 | 纯本地管线 |

### 4.5 hermitix-lobby（游戏域，13 页）

| src/ 模块 | 页面（路由） | 功能点 | 契约/表锚点 |
|---|---|---|---|
| `lib.rs`、`home.rs`（最近游玩/收藏/快捷入口） | 游戏库首页 `lobby.home` | LOB-21/SC-07 | 04 §4.5 lobby 组（38 条）；03 §4.5 lobby.db |
| `library.rs`（游戏墙+平台/年份筛选+大字视图） | 游戏库 `lobby.library` | LOB-01/02/23 | 04 §4.5 游戏 4 路由+管理-刮削 6 路由（均 admin 面） |
| `detail.rs`（元数据/成就/时长/多版本切换） | 游戏详情 `lobby.detail` | LOB-03/04/21 | 管理-刮削 6 路由（match）；成就无端点承载，时长=play_sessions 本地 |
| `launch.rs`（启动遮罩→就绪检查→拉起全屏） | 启动与运行 `lobby.launch` | LOB-13/15/22 | 本机进程+Guard(GPU/Audio) |
| `emulators.rs`（核心/BIOS/固件三 Tab+一键下载） | 模拟器管理 `lobby.emulators` | LOB-24 | 一键下载走 net::download |
| `steam.rs`（库扫描+steam:// 深链） | Steam 集成 `lobby.steam` | LOB-05 | 本机扫描 |
| `sources.rs`（库来源增删+单源重扫） | 来源管理 `lobby.sources` | LOB-01/02 | 本机（04 卷实证零 sources 路由；library_sources 本地投影） |
| `conflicts.rs`（缺核心/BIOS 一键修复+校验+自动续启） | 冲突中心 `lobby.conflicts` | LOB-22/24 | 修复管线 |
| `sync.rs`（outbox 状态/游标/手动触发/冲突裁决） | 云同步 `lobby.sync` | LOB-27 | WS `/ws/sync`；B-16 客户端适配器（单数 entity_id+flag） |
| `stats.rs`（各游戏时长统计） | 统计 `lobby.stats` | LOB-21 | 本地聚合 |
| `catalog.rs`（插件/包目录浏览安装，M6 不做无排期入口） | 目录中心 `lobby.catalog` | LOB-25 | ADR-011 服务端 PackageRegistry 消费 |
| `admin.rs`（用户/角色/注册开关/PIN 重置，仅 dad） | 管理后台 `lobby.admin` | LOB-26 | auth users 管理面（LOBBY-D08 仅登录密码） |
| `screenshots.rs`（截图/录制管理，M6 键位预留不发入口） | 截图与录制 `lobby.screenshots` | LOB-28 | 本机媒体面 |

> 平移来源（`备份/旧项目-20261127/hermitix-lobby/`）：`hermit-scanner/metadata/emulator/steam/core/db/sync` 七模块拍平为 crate 内子模块（02 §2.3 修订行），`hermit-db` 测试 5 文件迁入 `tests/` 为红线基线。

### 4.6 hermitix-office（办公域，块式文档工作台）

| src/ 模块 | 落点 | 依据 |
|---|---|---|
| `lib.rs`、`blockdoc.rs`（BlockDoc 唯一编辑面） | OFF-E 系列 | 需求文档/领域细分/办公领域/功能点与场景设计.md |
| `reader.rs`（多格式只读阅读）/ `pdf.rs`（PDF 只读+批注+填表） | OFF-E 系列 | 同上 |
| `convert.rs`（纯 Rust 库链转换，adapter 模式） | OFF-E 系列 | 同上 |
| `cache.rs`（office.db 缓存镜像接线） | 03 §4.7 office.db 九件套 | 14:26 产品级存储裁决（本地全缓存化） |

## 5. app（桌面 GTK 壳）

```
app/src/
├── main.rs              # 入口：Profile 解析→单实例锁→panic hook→常量装配→GTK Application→首域激活
├── bootstrap.rs         # 组装：五层 crate 构造顺序、依赖注入、路由汇总表注册
├── shell/               # 壳页面（公共 7 页，05 §1.4）
│   ├── login.rs         # shell.login：扫码/账密/自动发现/手动兜底（注册分支并 lobby.admin）
│   ├── home.rs          # shell.home：continue_items 混排+域磁贴（HomeCard 通道）
│   ├── search.rs        # shell.search：Ctrl+K 已注册域分区（full 七域；learn 不建 items 视图）
│   ├── settings.rs      # shell.settings：八类 Section+experiments（家长区块 PIN）
│   ├── notifications.rs # shell.notifications：三级通知+专注模式
│   ├── pin.rs           # shell.pin：PIN 键盘模态（校验走服务端 argon2id，B-17）
│   └── about.rs         # shell.about：版本/更新/日志导出/诊断
├── audio_session.rs     # BackgroundAudioSession 持有表（音乐后台播放=app 层，02 §2.3 media 平移行）
├── channels.rs          # build.rs 注入常量的运行期镜像（渠道/feed）
└── resources/           # GTK 资源（ui 定义若用蓝图 XML）
```

> 禁业务逻辑（>300 行=重构信号，02 §2.3）；Android/Apple 壳为同级独立仓原生壳（ADR-013），不含业务判断。

## 6. xtask（独立 workspace）

```
xtask/src/
├── main.rs      # 子命令分发（doctor/manifest/scanner/workspace/report）
├── doctor.rs    # 环境体检（gnu 工具链/MSYS2/GTK4/mpv 检测）
├── manifest.rs  # workspace 成员清单模型（DOMAINS 12 成员口径）
├── model.rs     # 数据模型（feature 冲突规则）
├── scanner.rs   # crate 扫描（Cargo.toml/feature 面）
├── workspace.rs # workspace 校验（members/exclude/workspace.package 一致性）
└── report.rs    # 报告输出
xtask/tests/fixtures/  # conflicts 10/10 夹具（与主 workspace 版本解耦）
```

