# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added (壳层持久化 2026-12-05)
- 域切换记录与启动恢复（Q1 余项）：core [shell] last_active_domain 段（解析/保存/空值 warning）；壳层 win.navigate 落盘收口 + resolve_start_domain 启动恢复（未知名/系统页回落总览）；冒烟 verify 断言 HERMITIX_SMOKE_EXPECT_DOMAIN + domain-fail 失败反馈模式。
- 审核 sweep 批次 3a（2026-12-05，规则 9）：通用基础/视频/图片四份 551 行逐字读完；修订 3 处（README vision 状态 stale 42/3→43/2 随 SEC-01 修复订正/衍字/尾注计数 9-8→7-10）；登记 404/403 口径分叉待服务端线。五门禁全绿。
- 审核 sweep 批次 2（2026-12-05，规则 9）：学习域+文件管理域六份 2027 行逐字读完；修订 5 处（LOS-05→LRN-05 编号错字/旧机硬编码路径→相对路径/衍字/繁体混入/§5.3 gap 标题 stale）；登记批次 3 待审 1356 行。五门禁全绿。
- 审核 sweep 批次 1（2026-12-05，规则 9）：办公域三份文档 1000 行逐字读完；修订 2 处（OFF-15 MoSCoW 矛盾收敛=用户终裁④为准；导入映射表错字）；登记剩余待审 3053 行（学习/文件管理/六基础域盘点）。五门禁全绿。
- 九域说明战略层逐字补读（2026-12-05，AGENTS 规则 9 全量）：6 域 12 处修订（四件套引言口径/嵌套括号/规划域状态/LOB 区间）；MED 23 vs 24 计数不一致登记待裁（牵动 112 总量，不擅自改需求册）；五门禁全绿。
- 文档目录三树分存重构（2026-12-05，AGENTS 硬规则 10）：交付方案/总树拆为 需求文档/方案文档/原型设计 三树 + 交接记录归交付成果（git mv 12 项，历史保留）；五门禁脚本路径迁移 + 全文 R-ref token 重写（三波残留清零）；README 重构；B1~B4 交付物逐字审核修正（08 状态/批次表/验收表、01 §0 落点、映射表噪声+SC 展开 bug）。五门禁全绿 124/107。
- 文档体系重构 B4（2026-12-05，08 计划收官）：07 卷增 GB/T 8567 测试册件要素映射头（§0 对表，11 要素）；用户文档册立项（新目录用户文档/，四卷规划+口径红线+验收）；08 §2/§5 回填 B1~B4 执行状态。五门禁全绿（123/107）。
- 文档体系重构 B3（2026-12-05）：新增用例原型映射表（用例-页-元素三向：39 页全量+SC-01~14 场景集合；页面/元素由原型 HTML 抽取、用例列由 05 来源列聚合含压缩记法展开）；proto_contract_check 扩列 G6（路由/场景/元素三重覆盖，负测实证）；顺手修正 B2 提交态一处 R-ref 违例与机校计数口径。
- 文档体系重构 B2（2026-12-05，全量）：01 卷增 GB/T 9385 SRS 规格头要素映射（§0）；九域说明补 DDD 战略层（限界上下文图/上下文映射/通用语言表/战术层摘要；办公/学习/文件管理新建说明）；check_docs 扩列 R-srs/R-ddd 两规则（负测实证生效）；双门禁 PASS 119/107。
- 文档体系重构 B1（2026-12-05，用户指令）：08-文档体系与编制规范立档（国标 GB/T 8567 册件骨架×GB/T 9385 SRS×DDD 领域层；册件映射表+G1~G8+B1~B4 批次+门禁扩列计划）+ README 规模口径订正（115 篇机校口径）与交接记录运行史声明。
- 音乐域第二批 UI（2026-12-05）：艺人→专辑→曲目两级 drill 浏览（面包屑路径 + 行点击下钻 + 专辑曲目复用曲目列表）；域 browse_artists/browse_albums/browse_album_tracks 本地优先读口。
- 音乐域首批 UI（2026-12-05）：曲库检索（镜像刷新+本地读）+ 收藏开关（本地累积先行）；播放后端未接线=UI 恒显态行、零播放请求（域 AudioOutput 仅测试替身）；music 域补 connect_with_tokens/connect_file/SqlitePool 再导出。
- 图片域删除与回收站（2026-12-05，D-VIS-01 客户端镜像兜底）：查看器删除两步确认（服务端硬删不可逆）+ 回收站模式（镜像行/剩余天数/行内还原带降级文案/清理已到期）+ 删除顺序纪律在域函数（先服务端确认后本地镜像）。
- 图片域写侧首批-上传入口（2026-12-05）：FileDialog 选路 → run_upload 即时上传（本地预检/流式 raw POST/终态）→ 三态反馈（进行中/成功自动回刷/失败带因）；v1 无队列持久化（UploadSession 编排留后续批）；run_upload Send 化（控制通道 borrow 先取值再匹配）。
- 图片域管理批（2026-12-05）：相册/分类清单浏览（本地缓存优先、空才回源同步）+ 按维度筛选时间线（galleryId/categoryId 服务端直读 + project_page 缓存镜像）；筛选横幅桥确认制（FilterApplied 才入 UI 态）；BrowseButtons 成束。
- 图片域首批 UI（2026-12-05）：时间线只读网格（刷新/加载更多，短批终止 T-VIS-03）+ 查看器叠层（详情+原图）；缩略图/原图字节走 B1 下载引擎落盘后 gdk 内容嗅探解码（presign URL 不喂控件）；vision client 增 connect_with_tokens（登录会话共享令牌库）+ db connect_file；UI/app/shell/pages 接线（vision+lobby 双渠道门）。
- size-gate 三渠道实测校准（REL-1 剩项）：minimal/standard/full 安装目录与 MSI 双上限由推定改实测标定（×1.15/×1.25 回归余量）；DLL 全枚举清单按现行 MSYS2 运行时闭包重录（61+4）；修复 dll_closure 系统目录判据缺陷（D-PKG-01：SystemRoot 形变下 System32 全家被误捆，105→61 DLL/91.7→44.9MB）。

### Added (方案阶段 2026-11)
- 融合方案 v1.0：docs/ 12 章体系（方案总览/架构/业务流程/API契约/功能点知识库 107 项/界面交互/组件库/代码结构/接入指南/发布流程/用户文档骨架）
- 质量门禁流程 PQ0~P5（07-质量保证）：机器校验 check_docs.py / 追溯审计 audit_trace.py / 冷读者二十问 / 红队四象限 / P5 终审材料包
- ADR-001~008：融合方案/资源互斥/多Profile/懒加载/四通道通信/Guard归属/可见性开关/系统集成
- 107 功能点：六域全覆盖 + 通用基础 16 项（含走查新增 COM-11~15、修订新增 COM-13/14）
- 业务流程 A~W 23 个（逐步可编码规格）；API 端点 53 个（统一信封+多设备复合键）
- 执行计划 80 张任务卡（0.5~2 人日，四要素齐全）+ 功能点→任务映射表

### Fixed (审计修复)
- 播放进度多设备覆盖（schema 复合主键 media_id+device_id）
- API 契约缺 13 个流程引用端点（§2.9 补录）
- stable=full 与 W3 骨架矛盾（ADR-007 功能可见性开关）
- 11 张卡链接层级/文件名规范/索引漏行（P1 机器校验 100+→0）
## [0.1.1] - 2026-12-03

### Changed
- 版本 0.1.1 发布（一键发版链：MSI/sha256 见 gitee Release）。

