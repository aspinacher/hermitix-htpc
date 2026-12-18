package com.bb_docs.hermitix.console;

import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.*;

/** CP-10 验收前置：SPA 资源在 jar/classpath 内完整可达；白名单脚本资产可直出。
 * 2026-12-16 批1：app.js 模块化拆分（主册 §3）——内容断言改为按 allConsoleJs（app.js + i18n.js + js/ 白名单模块）核对，
 * 个别文件归属断言（bindActions 留 app.js、阅读器动态加载留 view-reader.js）保持原文件；函数→文件归属见批1 manifest。 */
class ConsoleResourcesTest {

    private static String assetText(String path) {
        byte[] b = ConsoleResources.asset(path);
        return b == null ? "" : new String(b, StandardCharsets.UTF_8);
    }

    /** 控制台全部 JS 内容拼接（批1 拆分后内容断言的归属口径）。 */
    private static String allConsoleJs() {
        StringBuilder sb = new StringBuilder(assetText("app.js")).append(assetText("i18n.js"));
        for (String p : ConsoleResources.ASSETS) {
            if (p.startsWith("js/")) sb.append(assetText(p));
        }
        return sb.toString();
    }

    @Test
    void indexIsCompleteHtml() {
        byte[] html = ConsoleResources.index();
        assertNotNull(html, "web/index.html 应在 classpath 内");
        String s = new String(html, StandardCharsets.UTF_8);
        String appJs = new String(ConsoleResources.asset("app.js"), StandardCharsets.UTF_8);
        String i18n = new String(ConsoleResources.asset("i18n.js"), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String readerJs = assetText("js/view-reader.js");
        // 第271轮：可配置应用标题（品牌）——遗留旧名「Hermitix 控制台」移除；标题动态取
        // /api/public/app-title（core.js loadAppTitle），静态默认 "Hermitix HTPC" 与服务端
        // AppTitleService.DEFAULT_TITLE 回落值一致；设置页新增「应用标题」卡（admin 保存入口）。
        assertTrue(s.contains("Hermitix HTPC"), "默认应用标题存在（可配置品牌回落值）");
        assertFalse(s.contains("Hermitix 控制台"), "遗留品牌名 Hermitix 控制台不得残留");
        assertTrue(s.contains("id=\"logoTitle\"") && s.contains("id=\"loginBrand\"") && s.contains("id=\"aboutDesc\""),
            "动态标题锚点齐备（顶栏 logo / 登录页品牌 / 关于页描述）");
        assertTrue(s.contains("id=\"appTitleCard\"") && s.contains("id=\"appTitleInput\"") && s.contains("data-act=\"app-title-save\""),
            "设置页应用标题卡存在（管理员编辑入口）");
        assertTrue(allJs.contains("/api/public/app-title"), "应用标题公开端点拉取存在（core.js loadAppTitle）");
        assertTrue(allJs.contains("/api/admin/app-title"), "应用标题 admin 保存端点调用存在（view-settings.js saveAppTitle）");
        assertTrue(allJs.contains("loadAppTitleCard") && allJs.contains("saveAppTitle"), "设置页应用标题读取/保存函数存在");
        assertFalse(allJs.contains("HX.settings.loadAppTitleCard") || allJs.contains("HX.settings.saveAppTitle"),
            "应用标题函数归属 core.js（HX.core 自暴露）；app.js 不得经 HX.settings 别名（undefined 覆盖全局的缺陷形态）");
        assertTrue(i18n.contains("\"应用标题\""), "i18n 词典含应用标题新文案（zh/en 双块）");
        assertTrue(allJs.contains("api/auth/login"), "登录调用存在（FP-C101，主脚本外置后查 app.js）");
        assertTrue(allJs.contains("/health"), "健康拉取存在（FP-C102，主脚本外置后查 app.js）");
        assertTrue(allJs.contains("/api/audit/events"), "审计查询存在（主脚本外置后查 app.js）");
        assertTrue(allJs.contains("api/libraries"), "视频库管理存在（Q-P53 网页版方向，主脚本外置后查 app.js）");
        assertTrue(allJs.contains("api/media/upload"), "视频上传入口存在（网页版方向）");
        assertTrue(allJs.contains("api/transcode"), "转码管理存在（网页版方向）");
        assertTrue(allJs.contains("loadMyTranscodeTasks"), "转码任务列表存在（不再只按 ID 手动查）");
        assertTrue(allJs.contains("m.titleRaw"), "条目标题须用模型字段 titleRaw（MediaItem 无 title，禁猜字段名）");
        assertTrue(allJs.contains("makePager("), "统一分页助手存在（usability-audit 分页族五视图同款修复）");
        assertTrue(allJs.contains("auditPager") && allJs.contains("photoPager") && allJs.contains("musicPager")
            && allJs.contains("shelfPager") && allJs.contains("historyPager") && allJs.contains("videoPager"),
            "六分页器实例齐备（审计/照片/音乐/书架/播放历史/视频——原五视图硬编码 limit 无翻页；批2 video 手写分页收编）");
        assertTrue(allJs.contains("body.data && body.data.items"), "docs 列表按实测形状 {code,data:{items}} 解析");
        assertTrue(allJs.contains("(b.format || \"-\").toUpperCase()"), "books format 同标准防崩（models 不保证非空）");
        // 批3（主册 §7 批3，EmptyState 收编）：静态 empty/zero div 移出 index.html，改由 shell.js EMPTY_STATES
        // 注册表 + EmptyState.mountStatic 生成挂载——断言载体由 HTML 移到注册表，「零结果态存在」语义不变。
        assertTrue(allJs.contains("id: \"shelfZero\""), "Carbon 空态两分：书籍有「过滤零结果」态（区分初始空；批3：EMPTY_STATES 注册表载体）");
        assertTrue(allJs.contains("id: \"videoItemZero\""), "Carbon 空态两分：视频条目有「过滤零结果」态（区分初始空；批3：EMPTY_STATES 注册表载体）");
        assertTrue(allJs.contains("function failMsg"), "错误态统一呈现存在（Cloudscape 三态规范的错误态）");
        assertTrue(allJs.contains("function esc(s)"), "XSS 防护 esc() 助手存在（用户可控字段进 innerHTML 前转义）");
        assertTrue(s.contains("aria-label=\"用户名\""), "关键输入有 aria-label（G4 placeholder 不当标签）");
        assertTrue(allJs.contains("tabIndex = 0"), "任务行键盘可及性（T3 tabindex+role+Enter/Space）");
        assertTrue(allJs.contains("aria-live"), "toast 容器 aria-live（G3 读屏播报）");
        assertTrue(allJs.contains("esc(b.title || b.id"), "books 用户可控字段（书名/作者）esc 转义");
        assertTrue(allJs.contains("esc(ev.detailJson"), "审计用户可控字段（detailJson）esc 转义");
        assertTrue(allJs.split("\\QfailMsg(\\E").length - 1 >= 6, "≥6 视图失败分支接入重试按钮（Cloudscape 错误态规范；批1：调用点分布于域文件）");
        assertTrue(allJs.contains("api/playback/history"), "播放历史存在（网页版方向）");
        assertTrue(allJs.contains("videoPageInfo"), "视频条目分页信息存在（库大时不丢条目；批2：pageNav 工厂生成元素保留该 id）");
        // 批2（分册1 §2）：videoPage 手工变量随 makePager pageNav 收编删除——重置语义由 videoPager.reset() 承接
        assertTrue(allJs.contains("videoPager.reset()"), "切库/扫描后应重置到第 1 页（批2：videoPager.reset 替代 videoPage=1）");
        assertTrue(s.contains("view-video"), "视频视图存在（Q-P53 网页版方向）");
        // 第 156 轮 IA 重构（用户反馈：域切换按钮化 + 左 logo 回首页 + 右头像登录登出）。
        assertTrue(s.contains("class=\"topbar\""), "顶栏骨架（IA 重构）");
        // 第 162 轮 IA（用户反馈：域应由「一个按钮」切换而非一排按钮；右上角头像按钮点开菜单）。
        assertTrue(s.contains("id=\"domainBtn\""), "单按钮域选择器存在");
        assertTrue(s.contains("id=\"domainMenu\""), "域下拉菜单容器存在");
        assertTrue(s.contains("id=\"userBtn\""), "用户头像按钮存在");
        assertTrue(s.contains("id=\"userMenu\""), "用户菜单容器存在（登录/登出）");
        assertTrue(allJs.contains("DOMAIN_LABEL"), "域标签表存在（单按钮当前域回显）");
        assertTrue(allJs.contains("domain-pick"), "域选择委托存在");
        assertTrue(allJs.contains("user-menu"), "用户菜单委托存在");
        // 第 163 轮 IA（用户反馈：域切换只有域；转码/播放历史归视频域子页；审计移用户菜单）。
        assertTrue(s.contains("id=\"videoSubnav\""), "视频域子导航存在（媒体库/转码/播放历史）");
        assertTrue(s.contains("id=\"view-settings\""), "设置视图存在（头像菜单入口）");
        assertTrue(s.contains("id=\"view-about\""), "帮助与关于视图存在");
        assertTrue(allJs.contains("VIDEO_SUBS"), "视频子页表存在");
        // 批2（分册1 §1）：vsub 等七动作收敛为通用 sub 动作（data-act="sub" + data-domain）
        assertTrue(allJs.contains("\"sub\":") && allJs.contains("function makeSubnav("), "视频子导航委托存在（批2：通用 sub 动作 + SUBNAV 注册表）");
        assertTrue(allJs.contains("user-nav"), "用户菜单导航委托存在（设置/关于/审计）");
        // 第 164 轮 IA 四批（用户：管理功能不放域首页）：图片域拆浏览/管理 + 分类 CRUD。
        assertTrue(s.contains("id=\"photoSubnav\""), "图片域浏览/管理子导航存在");
        assertTrue(s.contains("id=\"photoManage\""), "图片管理面板存在（管理功能沉降处）");
        assertTrue(allJs.contains("loadCategoryManage"), "分类管理函数存在（CRUD）");
        assertTrue(allJs.contains("photoSub = makeSubnav("), "图片子导航委托存在（批2：makeSubnav 落地）");
        // 第 165 轮 IA 四批推广：音乐域拆浏览/管理（扫描沉降，播放器与浏览留首页）。
        assertTrue(s.contains("id=\"musicSubnav\""), "音乐域浏览/管理子导航存在");
        assertTrue(s.contains("id=\"musicBrowse\""), "音乐浏览面板存在");
        assertTrue(allJs.contains("musicSub = makeSubnav("), "音乐子导航函数存在（批2：markMusicSub 收编为 makeSubnav 实例）");
        // 第 166 轮 IA 四批推广：书籍域拆浏览/管理（上传沉降，书架留首页）。
        assertTrue(s.contains("id=\"booksSubnav\""), "书籍域浏览/管理子导航存在");
        assertTrue(allJs.contains("booksSub = makeSubnav("), "书籍子导航函数存在（批2：markBooksSub 收编为 makeSubnav 实例）");
        // 第 168 轮 IA 四批推广：文档域拆浏览/管理（上传沉降，文档库留首页）。
        assertTrue(s.contains("id=\"docsSubnav\""), "文档域浏览/管理子导航存在");
        assertTrue(allJs.contains("docsSub = makeSubnav("), "文档子导航函数存在（批2：markDocsSub 收编为 makeSubnav 实例）");
        // 第 169 轮 IA 四批收尾：学习域拆复习/管理（复习流留首页，卡组管理沉降）——六域全部落地。
        assertTrue(s.contains("id=\"learnSubnav\""), "学习域复习/管理子导航存在");
        assertTrue(allJs.contains("learnSub = makeSubnav("), "学习子导航函数存在（批2：markLearnSub 收编为 makeSubnav 实例）");
        // 第 172 轮 视觉打磨：六域 hero 统计条（health 主计数 + 各域真实端点副计数）。
        // 第259轮：图片域统计条已从 page-head 移到底部状态栏（photoStatusBar），
        // 断言跟随设计（旧 id=photoStats 已不存在；app.js 侧 renderDomainStats 调用点同步迁移）。
        assertTrue(s.contains("id=\"photoStatusBar\""), "图片域统计移到底部状态栏");
        assertTrue(s.contains("id=\"photoSelToggle\""), "图片批量选择入口存在");
        assertTrue(s.contains("id=\"learnStats\""), "学习域统计条存在");
        assertTrue(allJs.contains("DOMAIN_STATS"), "域统计规格表存在（键名 live 核验）");
        assertTrue(allJs.contains("renderDomainStats"), "域统计渲染函数存在");
        // 第 173 轮 视觉打磨：音乐三栏布局 + 书架进度条（替代纯文本）。
        // 第227轮：音乐浏览页已从 music-cols 迁移到统一的 photo-cols 两栏侧栏（artistTree 入 cat-tree-side）。
        assertTrue(s.contains("id=\"artistTree\" class=\"cat-tree cat-tree-side\""), "音乐浏览页艺术家树在统一侧栏内（第227轮迁移）");
        assertTrue(allJs.contains("progressBar"), "进度条函数存在（书籍进度可视化）");
        // 第 177 轮 体验细化：图片灯箱（原图优先+左右翻页+键盘导航+位置提示）。
        assertTrue(s.contains("id=\"lbNav\""), "灯箱导航条存在");
        assertTrue(allJs.contains("lbGo"), "灯箱翻页函数存在（循环取模）");
        assertTrue(allJs.contains("ArrowLeft"), "灯箱键盘导航存在（左右键）");
        assertTrue(allJs.contains("/original"), "原图端点优先存在（thumb 兜底）");
        // 第 178 轮 体验细化：epub 字号/翻页控件 + 音乐连播队列。
        assertTrue(s.contains("id=\"epubCtl\""), "epub 阅读控件存在（翻页/字号）");
        assertTrue(allJs.contains("epubFontStep"), "epub 字号调节函数存在（80~220 夹取）");
        assertTrue(allJs.contains("musicQueueNext"), "音乐连播函数存在（ended 自动下一首）");
        // 第 179 轮 体验细化：播放器手动切歌 + 转码进度轮询。
        assertTrue(s.contains("data-act=\"music-prev\""), "播放器上一首按钮存在");
        assertTrue(allJs.contains("function musicQueuePrev"), "上一首函数本体存在（防引用悬空）");
        assertTrue(allJs.contains("tcPollTimer"), "转码轮询定时器存在（活动任务自刷）");
        assertTrue(allJs.contains("tcLastState"), "转码终态跃迁跟踪存在（完成 toast）");
        assertTrue(s.contains("class=\"rv-card\""), "学习复习卡放大化存在（Anki 式大卡面）");
        assertTrue(s.contains("rv-front") && s.contains("rv-back"), "复习卡正背面分区存在");
        assertTrue(s.contains("id=\"settingsPluginTable\""), "设置页插件清单表存在（真实 /health 数据，避开首页同名表）");
        // 第 189 轮：书籍多级分类管理面板 + 浏览页分类树筛选 + 书架挂分类。
        assertTrue(s.contains("id=\"bookCatTable\""), "书籍分类管理表存在");
        assertTrue(s.contains("id=\"bookCatTree\""), "书籍浏览页分类树筛选存在");
        assertTrue(allJs.contains("loadBookCatManage"), "书籍分类管理渲染函数存在");
        assertTrue(allJs.contains("bcat-pick"), "书籍分类树筛选委托存在");
        // 第 191 轮：视频海报格接 V9 poster 端点（失败静默保占位，禁假图）。
        assertTrue(allJs.contains("/poster"), "视频海报格请求 poster 端点存在");
        assertTrue(allJs.contains("URL.createObjectURL(b2)"), "海报格 blob 加载（流式字节，禁回退预签名直链）");
        // 第 192 轮：设置页对象存储端点只读展示（media /api/health；禁假数据）。
        assertTrue(allJs.contains("storage-row") || allJs.contains("对象存储端点"), "设置页存储端点只读行存在");
        // 第 196 轮：首页内容概览磁贴（六域实时计数+点击进域；消费优先 IA）。
        assertTrue(s.contains("id=\"domainTiles\""), "首页六域磁贴容器存在");
        assertTrue(allJs.contains("renderDomainTiles"), "磁贴渲染函数存在（真实计数禁假数字）");
        assertTrue(allJs.contains("renderDomainTiles();"), "refresh 挂磁贴渲染存在");
        // 第 203 轮：metricValue 必须按 /health 信封 data.checks 读 metrics（原裸 h.checks 恒空 → 磁贴全显 -）。
        assertTrue(allJs.contains("(h.data && h.data.checks) || h.checks"), "磁贴/域统计按信封 data.checks 读 metrics（203 轮磁贴计数修复）");
        assertFalse(allJs.contains("HEALTH_CACHE = {}"), "health 拉取失败不得落永久空缓存（恢复后仍显 - 的缺陷形态不得复活）");
        // 第 197 轮：转码任务五态徽章。
        assertTrue(allJs.contains("function statusBadge"), "转码状态徽章函数存在（五态）");
        assertTrue(allJs.contains("td3.appendChild(statusBadge(tk.status))"), "任务表状态列接徽章存在");
        assertTrue(s.contains("st-badge"), "徽章 CSS 存在（run/queue/ok/fail/cancel 五态色）");
        // 第 198 轮：Anki 式复习快捷键（空格显示答案/1-4 评分）；第283轮（delivery-flow-gate R4 裁决=删）：图例与双态教学提示删除，键盘功能保留。
        assertFalse(s.contains("kb-legend"), "复习快捷键图例已删（第283轮 R4：教学性界面文案清除）");
        assertFalse(s.contains("reviewHint"), "复习双态提示元素已删（第283轮 R4；键盘功能保留于 app.js）");
        assertTrue(allJs.contains("空格=显示答案") || allJs.contains("e.key === \" \""), "空格快捷键分支存在（功能保留）");
        assertFalse(allJs.contains("空格显示背面"), "双态教学提示文案不得残留（第283轮 R4）");
        // 第 199 轮：播放历史迷你进度条（position/duration 真实百分比）。
        assertTrue(allJs.contains("function historyProgress"), "历史进度条函数存在");
        assertTrue(allJs.contains("td2.appendChild(historyProgress(r.positionSeconds, r.durationSeconds))"), "历史已播位置列接进度条存在");
        assertTrue(s.contains("hbar .fill"), "历史进度条 CSS 存在");
        // 第 200 轮：登录页品牌化（徽标圆+居中卡片+输入间距）。
        assertTrue(s.contains("brand-glyph"), "登录页品牌徽标存在");
        assertTrue(s.contains("#view-login .card"), "登录页卡片居中收宽存在");
        // 第 201 轮 响应式重构守卫：核心组件规则必须全局（不得再被困移动端查询）。
        int cssStart = s.indexOf("<style>");
        int mqAt = s.indexOf("@media (max-width: 1023px)");
        int catAt = s.indexOf(".cat-tree { min-width");
        int subAt = s.indexOf(".subnav { display: flex");
        int kvAt = s.indexOf(".kv { display: grid");
        assertTrue(cssStart >= 0 && mqAt >= 0 && catAt >= 0 && catAt < mqAt, "分类树规则必须在媒体查询之外（桌面端生效）");
        assertTrue(subAt >= 0 && subAt < mqAt, "子导航规则必须在媒体查询之外（桌面端生效）");
        assertTrue(kvAt >= 0 && kvAt < mqAt, "KV 表规则必须在媒体查询之外（桌面端生效）");
        assertTrue(!s.contains(".sidebar { position: static"), "第 156 轮遗留死规则（sidebar）不得复活");
        // 第 226 轮 布局统一守卫：full-bleed 双轨制不得复活；侧栏/卡片间距走令牌；断点口径唯一。
        assertFalse(s.contains("width: 100vw; margin-left: calc(50% - 50vw)"), "第226轮：9-view 全宽出栏双轨制不得复活（.page 宽度口径必须唯一）");
        assertFalse(s.contains("max-width: 1200px"), "第226轮：.page 硬收窄 1200px 不得复活（宽屏空间浪费根因）");
        assertTrue(s.contains("--side-w: 240px"), "第226轮：侧栏列宽令牌 --side-w 存在（原 230/260 两值统一）");
        assertTrue(s.contains("var(--side-w)"), "第226轮：photo-cols/music-cols 侧栏列宽引用 --side-w 令牌");
        assertFalse(s.contains("@media (max-width: 900px)"), "第226轮：900px 独立断点不得存在（与 1023px 主断点双轨并存 = 风格不一致）");
        assertTrue(s.contains(".photo-cols { grid-template-columns: 1fr; }"), "第226/227轮：1023px 主断点统一收拢 photo-cols 单栏（music-cols 已并入 photo-cols）");
        assertTrue(s.contains(".kv { max-width: 760px; }"), "第226轮：KV 表可读行宽自限（满宽下大片留白根因）");
        // 第227轮 布局第二批守卫：音乐/文档浏览页统一为 photo-cols 两栏侧栏模式；manage 区统一 grid2；music-cols 死规则清除。
        assertTrue(s.contains("id=\"docTagTree\" class=\"cat-tree cat-tree-side\""), "第227轮：文档浏览页标签树迁入 cat-side 侧栏");
        assertFalse(s.contains("class=\"music-cols\""), "第227轮：music-cols 容器不得残留（已统一为 photo-cols）");
        int grid2Count = s.split("class=\"grid2\"", -1).length - 1;
        // 第249轮·首页重设计：首页不再用 grid2（改为「域大卡 + 运维详情折叠」），双栏网格回收为 7 处（设置/关于/五个管理页）。
        assertTrue(grid2Count >= 6, "第227轮：grid2 双栏至少覆盖 设置/关于/五个管理页（第249轮首页重设计后实际 " + grid2Count + "）");
        assertTrue(s.contains("id=\"domainTiles\"") && s.contains("class=\"ops\""), "第249轮：首页重设计后应为「域大卡 + 运维详情折叠」结构");
        int photoColsCount = s.split("class=\"photo-cols\"", -1).length - 1;
        assertTrue(photoColsCount >= 5, "第227轮：photo-cols 两栏至少覆盖 图片/视频/书籍/音乐/文档浏览页（实际 " + photoColsCount + "）");
        // 第228轮：统计条改为自适应网格填满卡片宽度（修复首页健康卡片右侧大片空白）。
        assertTrue(s.contains(".stat-strip { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));"), "第228轮：stat-strip 自适应网格填满卡片");
        assertTrue(s.contains(".chips { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));"), "第228轮：chips 自适应网格填满卡片（首页健康统计）");
        // 第233轮·批G：相册创建选存储
        assertTrue(s.contains("id=\"albumStorage\""), "第233轮：相册创建表单含对象存储下拉");
        assertTrue(s.contains("id=\"albumPrefix\""), "第233轮：相册创建表单含存储路径输入");
        assertTrue(allJs.contains("loadAlbumStorageOptions"), "第233轮：存储选项加载函数存在");
        assertTrue(allJs.contains("body.storageProfileId"), "第233轮：创建相册传存储绑定参数");
        // 第234轮·批H：视频库/学习卡组同款
        assertTrue(s.contains("id=\"libStorage\""), "第234轮：新建媒体库表单含存储下拉");
        assertTrue(s.contains("id=\"deckStorage\""), "第234轮：新建卡组表单含存储下拉");
        assertTrue(allJs.contains("fillStorageSelect"), "第234轮：通用存储选项填充函数存在");
        assertTrue(allJs.contains("payload.storage_profile_id"), "第234轮：建媒体库传存储参数");
        // 第235轮·批H：歌单/书籍分类/文档标签同款
        assertTrue(s.contains("id=\"playlistStorage\""), "第235轮：新建歌单表单含存储下拉");
        assertTrue(s.contains("id=\"catStorage\""), "第235轮：新建书籍分类表单含存储下拉");
        assertTrue(s.contains("id=\"tagStorage\""), "第235轮：新建文档标签表单含存储下拉");
        assertTrue(allJs.contains("function createPlaylist"), "第235轮：歌单创建函数（补 UI 缺口）");
        assertTrue(allJs.contains("loadPlaylistManage"), "第235轮：歌单管理列表渲染存在");
        // 第236轮：侧栏两级树（相册/分类并列 + 分组标题），消灭「分类属于谁」
        assertTrue(s.contains("id=\"albumTreeBody\""), "第236轮：相册渲染进侧栏（albumTreeBody）");
        assertTrue(s.contains("id=\"albumGroupTitle\"") && s.contains("data-i18n=\"相册\""), "第249轮：侧栏改为一棵树，相册为一级标题（原「相册·精选集合/分类·归属地」两组并列已废）");
        assertTrue(allJs.contains("listByAlbum") || allJs.contains("albums/\" + a.id + \"/categories"), "第249轮：相册内分类经相册作用域端点加载（V10 album_id）");
        assertTrue(allJs.contains("function pickAlbum"), "第236轮：侧栏点相册筛选函数存在");
        // 第236轮增补（判读反馈修复）：三条标题→一条、双高亮、空态占格
        assertTrue(s.contains("side-group-title-main"), "第236轮：侧栏头部合并为单一标题（消除三条标题并存）");
        assertTrue(s.contains("photo-stage"), "第236轮：照片空态覆盖层（不再占网格格与照片并列）");
        assertTrue(allJs.contains("cat-new-under") && allJs.contains("cat-rename") && allJs.contains("cat-delete"),
            "第249轮：创建分类按钮在相册行（cat-new-under），且分类支持改名/删除（用户反馈）");
        // 第282轮（用户口径「界面上不要加注释」+ delivery-flow-gate R4）：关系说明行删除（原第249轮断言随文案一并退役）。
        assertFalse(s.contains("side-rel-hint"), "第282轮：侧栏关系说明行（side-rel-hint）不得残留");
        assertTrue(allJs.contains("id !== \"\" && id === cur"), "第236轮：相册根节点不参与高亮（双高亮修复）");
        // 第237轮：两级树推广五域（head 语义化 + learn 卡组侧栏）
        assertTrue(s.contains("音乐库 · 曲目浏览"), "第237轮：音乐侧栏标题语义化");
        assertTrue(s.contains("媒体库 · 空间"), "第237轮：视频侧栏标题语义化");
        assertTrue(s.contains("分类 · 归属地"), "第237轮：书籍侧栏标题语义化");
        assertTrue(s.contains("标签 · 归类"), "第237轮：文档侧栏标题语义化");
        assertTrue(s.contains("卡组 · 学习空间"), "第237轮：学习域新增卡组侧栏");
        assertTrue(allJs.contains("function renderDeckSidebar"), "第237轮：卡组侧栏渲染函数");
        // 第238轮·§3 相册密码前端
        // 批2（分册1 §4）：#albumPwModal 第二模态并入统一 #modal——口令表单由 openAlbumPw 动态构建（id 保留），
        // 423 解锁链行为不变（下方 openAlbumPw/submitAlbumPw/readAlbumPhotos/X-Space-Unlock/hermitix_album_tokens 断言继续盯链）。
        assertTrue(allJs.contains("albumPwInput") && allJs.contains("Modal.open("), "第238轮：相册密码/解锁对话框存在（批2：并入统一模态，口令表单动态构建）");
        assertFalse(s.contains("id=\"albumPwModal\""), "第238轮：独立第二模态 DOM 不得残留（批2 已并入统一模态）");
        assertTrue(allJs.contains("function openAlbumPw"), "第238轮：解锁/设密弹窗函数");
        assertTrue(allJs.contains("function submitAlbumPw"), "第238轮：口令提交（解锁/设密/取消）");
        assertTrue(allJs.contains("function readAlbumPhotos"), "第238轮：读相册的 423→弹解锁流程");
        assertTrue(allJs.contains("X-Space-Unlock"), "第238轮：解锁令牌经请求头发送（第246轮统一为 X-Space-Unlock，六域同名）");
        assertTrue(allJs.contains("hermitix_album_tokens"), "第238轮：令牌本地存储（不含明文口令）");
        // 第259轮·用户明确口径「首页不需要打开播放器的按钮」：首页 page-actions 里的
        // CTA 按钮已移除；播放器仍可经 /player 直接访问，视频域页内与首页「业务入口」
        // 链接卡片保留（那是导航卡不是按钮，用户未要求移除）。用户口径优先（规则24）。
        String homeSeg = s.substring(s.indexOf("<section id=\"view-home\""),
                s.indexOf("<section id=\"view-photos\""));
        assertFalse(homeSeg.contains("player-entry") || homeSeg.contains("data-i18n=\"打开播放器\""),
                "第259轮：首页不再有「打开播放器」按钮（用户口径）");
        assertTrue(s.contains("href=\"/player\""), "播放器仍可经 /player 访问（首页业务入口卡/视频域入口）");
        // 第242轮：多语言（i18n）
        assertTrue(s.contains("src=\"/console/i18n.js\""), "第242轮：i18n.js 在 app.js 之前加载（非 defer）");
        assertTrue(s.contains("id=\"settingsLangSwitch\""), "第248轮：语言切换器已按用户要求移到设置页宿主（顶栏 langSwitch 移除）");
        assertTrue(s.contains("data-i18n=\"settings.language\""), "第248轮：设置页语言卡片存在");
        assertTrue(i18n != null && i18n.contains("\"zh-CN\"") && i18n.contains("\"en\""), "第242轮：词典含中英两套");
        assertTrue(allJs.contains("function mediaTypeLabel"), "第242轮：媒体库类型本地化（movie/tv → 电影/剧集）");
        assertTrue(allJs.contains("function T(k)"), "第242轮：JS 侧取文案助手存在");
        // 第241轮·§5 布局重设计（第277轮·空间浪费修复批④：常量 56px→88px——原值只扣顶栏未计 .content
        // 上下内边距，致每页文档高度 ≥ 视口+72px 的幻影滚动；88px = 顶栏56+上16+下16）
        assertTrue(s.contains("calc(100dvh - 88px)"), "第241轮：内容区吃满视口（min-height 常量经第277轮修正为 88px）");
        assertTrue(s.contains("align-items: stretch !important"), "第241轮：两栏同高（撤掉 align-items:start）");
        assertTrue(s.contains("max-height: none !important"), "第241轮：表格/侧栏树撤掉矮钳制（60vh/520px）");
        assertTrue(s.contains(".photo-stage > .empty"), "第241轮：空态在弹性链内填满居中");
        assertTrue(allJs.contains("function pickDeck"), "第237轮：点卡组筛选复习队列");
        assertTrue(s.contains("#albumTreeBody .cat-root.active { color: var(--color-ink2) !important;"),
                "第236轮：相册组根节点 CSS 永久禁高亮（双保险，杜绝双高亮）");
        // 第 185 轮：docs 多级标签管理面板 + 浏览页标签树筛选。
        assertTrue(s.contains("id=\"docTagTable\""), "docs 多级标签管理表存在");
        assertTrue(s.contains("id=\"docTagTree\""), "docs 浏览页标签树筛选存在");
        assertTrue(allJs.contains("loadDocTagManage"), "docs 标签管理渲染函数存在");
        assertTrue(allJs.contains("doc-tag-pick"), "标签树筛选委托存在");
        assertTrue(allJs.contains("localeCompare"), "插件清单排序渲染存在");
        assertTrue(allJs.contains("className = \"prof\""), "转码档位徽章存在");
        assertTrue(allJs.contains("SUCCEEDED"), "转码终态判定存在（成功/失败/取消）");
        assertTrue(allJs.contains("addEventListener"), "连播 ended 监听挂载存在");
        assertTrue(allJs.contains("cell.appendChild(progressBar(pc))"), "书架进度单元格接入进度条");
        // 第 174 轮 视觉打磨：照片日期分组头 + 学习统计迷你条。
        assertTrue(allJs.contains("month-head"), "照片按月轻分组头存在（重设计后时间线形式）");
        assertTrue(allJs.contains("mini-bar"), "学习统计迷你条存在");
        assertTrue(allJs.contains("grid._seenMonth"), "月分组 seen 兜底存在（分页追加重见过期不重复出头）");
        // 第 175 轮 视觉打磨：视频条目海报列 + 首页业务卡图标。
        assertTrue(s.contains("class=\"vpost\"") || allJs.contains("vpost"), "视频海报列存在（占位禁假图）");
        assertTrue(s.contains("class=\"ico\""), "首页业务卡图标存在");
        assertTrue(s.contains("<th data-i18n=\"海报\">海报</th>"), "视频条目表头含海报列（第243轮 i18n 后带 data-i18n）");
        // 第 167 轮 IA 四批推广：视频域加「管理」tab（新建库/媒体库表/上传沉降），条目留浏览。
        assertTrue(s.contains("id=\"videoManage\""), "视频管理面板存在（新建库/上传沉降）");
        assertTrue(s.contains("id=\"videoItems\""), "视频条目浏览面板存在");
        assertTrue(allJs.contains("renderSettings"), "设置渲染函数存在（真实信息，禁假控件）");
        assertTrue(s.contains("data-act=\"home\""), "左上 logo 点击回首页");
        assertTrue(s.contains("id=\"userBadge\""), "右上角用户头像位");
        // 第 162 轮：独立登录钮并入用户头像菜单（用户反馈：头像按钮点开出现登录登出菜单）。
        assertTrue(s.contains("id=\"userLoginItem\""), "用户菜单内含登录项");
        assertTrue(s.contains("id=\"userLogoutItem\""), "用户菜单内含登出项");
        assertFalse(s.contains("class=\"sidebar\""), "旧左侧栏已移除");
        // 第 156 轮：VIEWS 完整性守卫——HTML 每个 view-* section 必须在路由表中。
        // 第 75 轮「VIEWS 漏项=白屏」教训复发（transcode/history 漏项致内容区全空，
        // 因 console JS 从未在真实浏览器执行，冒烟与 harness 结构性失明）→ 全集核对。
        java.util.regex.Matcher vm = java.util.regex.Pattern.compile("id=\"view-([a-z]+)\"").matcher(s);
        java.util.Set<String> viewIds = new java.util.TreeSet<>();
        while (vm.find()) viewIds.add(vm.group(1));
        assertTrue(viewIds.size() >= 12, "视图 section 数量应 >=12（第249轮：一次 HTML 编辑误删 view-photos 的 id 属性，导致该视图全白而 smoke 未报——故升级为全集核对），实测 " + viewIds.size());
        // 第249轮加固：VIEWS 路由表与 HTML section 必须一一对应（双向），
        // 任何一侧缺项都会让某个视图进入后内容区全空（本次事故正是 HTML 侧少了 view-photos）。
        assertTrue(allJs.contains("const VIEWS = ["), "app.js 应含 const VIEWS = [...] 路由表（第249轮加固）");
        for (String need : new String[] {"login","home","photos","video","music","books","learn","docs","settings","about","audit","reader"}) {
            assertTrue(viewIds.contains(need), "HTML 必须有 id=view-" + need + " 的 section（缺=该视图全白）");
        }

        for (String v : viewIds) {
            assertTrue(allJs.contains("\"" + v + "\""), "VIEWS 路由表必须含 " + v + "（漏项=该视图进入后内容区全空）");
        }
        assertTrue(allJs.contains("id: \"video\""), "DOMAINS 注册表必须含 video（批1 §6.4：VIEWS 由 DOMAINS 派生，缺 dereg 会导致视图永不显示）");
        // 会话保持锚点随 CSP 外置迁移：index.html 已无内联脚本，载体在 app.js（下方双键断言）。
        assertTrue(
            allJs.contains("hermitix_token") && allJs.contains("hermitix.token"),
            "双页共享会话：两键读写并存（Q-P53 网页版方向）"
        );
        assertTrue(allJs.contains("/api/auth/refresh"), "token 刷新调用存在（30 分钟过期自动续期）");
        assertTrue(allJs.contains("hermitix_refresh"), "refresh 落盘存在（轮换后更新）");
        assertTrue(allJs.contains("pollTranscodeTask"), "转码进度自动轮询存在");
        assertTrue(allJs.contains("\"done\""), "终态集合须含 done（源码 TranscodeTask.DONE，禁猜 completed）");
    }

    @Test
    void indexHtmlIsWellFormed() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        assertTrue(s.contains("</style>"), "样式块必须闭合（存量损伤回归防线）");
        assertTrue(s.contains("</html>"), "文档必须闭合");
        assertTrue(s.indexOf("</style>") < s.indexOf("</head>"), "样式块应在 head 内闭合");
    }

    @Test
    void allowlistedAssetsAreReachable() {
        for (String path : ConsoleResources.ASSETS) {
            byte[] bytes = ConsoleResources.asset(path);
            assertNotNull(bytes, "白名单资产应在 classpath 内: " + path);
            assertTrue(bytes.length > 0, "白名单资产非空: " + path);
        }
    }

    @Test
    void nonAllowlistedPathReturnsNull() {
        assertNull(ConsoleResources.asset("index.html"), "index 不走资产通道");
        assertNull(ConsoleResources.asset("../secret"), "路径穿越不在白名单");
        assertNull(ConsoleResources.asset(null), "空路径安全返回");
        assertNull(ConsoleResources.asset("evil.js"), "白名单外一律回退 SPA");
    }

    /** 第 134 轮：第 95~129 轮可用性/缺陷族修复的 repo 原生回归断言（构建门禁与 live 冒烟同代）。 */
    @Test
    void indexKeepsUsabilityAndFamilyFixRegressions() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String appJs = new String(ConsoleResources.asset("app.js"), StandardCharsets.UTF_8);
        String allJs = allConsoleJs(); // 2026-12-16 批1：拆分后内容断言归属口径
        // L2: token 过期重登引导（第 95 轮高危）
        assertTrue(allJs.contains("expireSession"), "refresh 失败须清会话并回登录页（L2）");
        assertTrue(allJs.contains("登录已过期，请重新登录"), "过期提示文案须明确（L2）");
        // L1: 全站 Enter 提交（第 95 轮高危）
        assertTrue(allJs.contains("e.key !== \"Enter\""), "Enter 键提交映射表存在（L1，主脚本外置后查 app.js）");
        // P1 族: historyMsg 元素与 failMsg null 护栏（第 95 轮高危 + 漏网防护）
        assertTrue(s.contains("id=\"historyMsg\""), "P1: historyMsg 元素必须在（整视图 TypeError 根因）");
        assertTrue(allJs.contains("if (!el) return;"), "failMsg 空值护栏存在（P1 同款族防崩）");
        // LE1: 删除成功反馈须校验 resp.ok（第 95 轮高危；主脚本外置后查 app.js）
        assertTrue(allJs.contains("if (resp.ok) { toast(T(\"卡组已删除：\""),
                "删除卡组禁假成功（LE1）；第243轮 i18n 后原文包 T()");
        // BK1/DC1/loadAlbums: 加载失败禁静默（第 95 + 129 轮，129 轮抓出漏网）
        assertTrue(allJs.contains("T(\"书架加载失败") || allJs.contains("书架加载失败"), "书架加载失败可见可重试（BK1）");
        assertTrue(allJs.contains("T(\"文档库加载失败") || allJs.contains("文档库加载失败"), "文档库加载失败可见可重试（DC1）");
        assertTrue(allJs.contains("T(\"相册加载失败，请重试\"") || allJs.contains("相册加载失败，请重试"), "相册加载失败禁伪装空态（129 轮漏网修复）");
        // LE6: 卡组统计列（第 122 轮，推翻契约限制误判；th 在 HTML、c-count 列类在 app.js）
        assertTrue(s.contains("<th data-i18n=\"卡片数\">卡片数</th>"), "卡组统计列表头存在（LE6；i18n 后带 data-i18n）");
        assertTrue(allJs.contains("class='c-count'"), "卡片数列渲染存在（LE6）");
        assertTrue(allJs.contains("dueByDeck"), "待复习按 deckId 分组计算（LE6）");
        // BK3: PDF 禁猜页 + 明示（第 122 轮）
        assertTrue(allJs.contains("PDF 页码跟踪待支持"), "PDF 拿不到真实页码须明示（BK3，主脚本外置后查 app.js）");
        assertTrue(allJs.contains("reportProgress(String(pct), pct)"), "修复 percent 参数错位（BK3 旁支 bug，主脚本外置后查 app.js）");
        // P3/P5: 播放历史渲染完整性（第 135 轮修：多行 edit 曾吞掉 pos 定义致 ReferenceError，
        // node --check 只查语法、冒烟不执行渲染，两道验证都抓不到 → 针对性断言防复发）。
        assertTrue(allJs.contains("const pos = r.positionSeconds"), "播放历史位置列变量必须在（曾因多行 edit 丢失）");
        assertTrue(allJs.contains("const dur = r.durationSeconds"), "播放历史时长列变量必须在");
        // P5: 相对时间助手（第 119 轮）
        assertTrue(allJs.contains("function relTime"), "相对时间助手存在（P5）");
        // G5: 模态焦点管理（第 119 轮）
        assertTrue(allJs.contains("modalLastFocus") && allJs.contains("modalFocusables"), "模态焦点三件套存在（G5）");
        // G3: toast 读屏播报（第 113 轮）
        assertTrue(s.contains("aria-live=\"polite\""), "toast aria-live 播报（G3）");
        // LE3: 评分双态提示（第 114 轮；第283轮 R4 裁决=删：双态教学提示删除，断言随文案退役翻转——键盘功能保留）
        assertFalse(allJs.contains("空格=正确") || allJs.contains("空格显示背面"), "评分双态教学提示不得残留（第283轮 R4）");
        // T5: 转码进度条（第 114 轮）
        assertTrue(allJs.contains("overflow:hidden"), "转码进度条容器存在（T5）");
        // V2: 上传进度 XHR（第 114 轮）
        assertTrue(allJs.contains("new XMLHttpRequest"), "上传进度走 XHR（V2）");
        assertTrue(allJs.contains("upload.onprogress"), "单文件上传百分比（V2）");
        // 图片域重设计：上传按钮在照片网格之前的上下文头（先进分类再上传）。
        int photoUploadBtn = s.indexOf("id=\"photoUploadBtn\"");
        int photoGrid = s.indexOf("id=\"photoGrid\"");
        assertTrue(photoUploadBtn > 0 && photoGrid > 0 && photoUploadBtn < photoGrid, "上传按钮须在照片网格之前（上下文头）");
        assertTrue(s.contains("id=\"catNewForm\"") && s.contains("cat-create-quick"), "分类就地新建入口存在（左侧栏）");
        assertTrue(s.contains("layout-toggle") && s.contains("data-act=\"photo-layout\""), "布局切换（网格/列表）存在");
        assertTrue(allJs.contains("hermitix_photo_layout"), "布局选择落盘记忆存在");
        assertTrue(allJs.contains("&categoryId="), "上传请求携带 categoryId（上传即落分类）");
        assertTrue(allJs.contains("photoCtxName"), "分类上下文名同步存在（syncPhotoCtx）");
        assertFalse(allJs.contains("albumSel"), "旧相册选择器已从浏览页移除");
        // 第 206 轮：上传断线根修——change 监听必须路由 photo-upload/video-upload（文件选择才触发 upload 函数）。
        assertTrue(appJs.split("name === \"photo-upload\"").length - 1 >= 2, "change 监听必须与 click 同样路由 photo-upload（上传断线回归守卫）");
        assertTrue(allJs.contains("请先在左侧选择一个分类"), "未选分类点上传必须有 toast 反馈（禁静默）");
        assertFalse(s.contains("id=\"photoUploadBtn\" disabled"), "上传按钮禁用态不得复活（禁用按钮连点击事件都不派发=零反馈）");
        assertTrue(s.contains("photo-side-toggle") && allJs.contains("hermitix_photo_side"), "左侧分类栏收起/展开开关存在且记忆");
        // 第 207 轮：缩略图服务端字节流 + blob 加载（预签名直链指向存储内网地址，浏览器不可达，禁复活）。
        assertTrue(allJs.contains("createObjectURL"), "缩略图/查看器走 blob 加载（禁回退预签名直链）");
        assertTrue(s.contains("id=\"albumFilter\"") && allJs.contains("albumId="), "浏览页相册筛选存在（相册成为真实浏览维度）");
        assertTrue(s.contains("videoTranscode") && s.contains("videoHistory"), "转码/播放历史收编为视频域内 tab（修切换无法切回）");
        assertTrue(s.contains("musicPlayerBar") && allJs.contains("musicPlayerBar"), "音乐播放条改为底部紧凑条（禁大长条占中）");
        assertTrue(s.contains("albumManageList") && s.contains("catManageTree") && allJs.contains("viewAlbum"), "管理页相册卡（计数/查看/改名/删除）与分类树就地操作");
        assertTrue(s.contains("musicFacetSel") && s.contains("musicFacetManage") && allJs.contains("loadMusicFacets"), "音乐属性维度：浏览页 facet 筛选 + 管理页配置卡（Phase 2）");
        assertTrue(s.contains("videoFacetSel") && s.contains("videoFacetManage") && allJs.contains("loadVideoFacets"), "视频属性维度：浏览页 facet 筛选 + 管理页配置卡（Phase 2）");
        assertTrue(s.contains("bookFacetSel") && s.contains("bookFacetManage") && allJs.contains("loadBookFacets"), "书籍属性维度：浏览页 facet 筛选 + 管理页配置卡（Phase 2）");
        assertTrue(allJs.split("\\QopenTaxPanel(\\E").length - 1 >= 4, "属性打标面板存在且接入音乐/视频/书籍三域（Phase 2 打标入口；批1：面板在 core、调用点在域文件）");
        // V7 多级分类树（第 158 轮·IA 要求「各域多级分类」第一域前端）：分类筛选由平面 select 改树面板。
        assertTrue(s.contains("id=\"catTree\""), "分类树容器存在（多级分类筛选）");
        assertTrue(allJs.contains("buildCategoryTree"), "前端建树函数存在（孤儿挂 roots 禁丢）");
        assertTrue(allJs.contains("cat-pick"), "分类树节点点击委托存在");
        assertFalse(s.contains("id=\"catSel\""), "旧平面分类 select 已移除");
        // 第 159 轮·音乐三级树（IA 各域多级分类）：artist-album-track 天然三级前端化。
        assertTrue(s.contains("id=\"artistTree\""), "艺术家树容器存在（音乐三级浏览）");
        assertTrue(allJs.contains("loadArtists"), "艺术家树加载函数存在");
        assertTrue(allJs.contains("album-scope"), "专辑精确 scope 委托存在");
        assertTrue(allJs.contains("music-scope-all"), "返回全部曲目委托存在");
        // T4b: 轮询可见指示（第 118 轮）
        assertTrue(s.contains("tcPollIndicator"), "转码轮询可见指示（T4b）");
        // H5: 指标 chip 口径（第 116 轮）
        assertTrue(allJs.contains("health 探针 metrics"), "指标 chip 统计口径 title（H5）");
        // M3: 播放行高亮（第 118 轮）
        assertTrue(s.contains("tr.playing"), "音乐播放行高亮（M3）");
        // 空态两分五视图（第 111/118 轮 T4 关闭）
        // 空态两分五视图（第 111/118 轮 T4 关闭；批3：静态 div 收编 EMPTY_STATES，断言载体移至注册表）
        for (String zero : new String[]{"photoZero", "musicZero", "shelfZero", "docsZero", "videoItemZero"}) {
            assertTrue(allJs.contains("id: \"" + zero + "\""), "零结果态必须在: " + zero);
        }
        // 分页族五视图接线（第 114 轮）
        for (String pager : new String[]{"photoPager", "musicPager", "shelfPager", "historyPager", "auditPager", "videoPager"}) {
            assertTrue(allJs.contains(pager + " = makePager"), "分页器实例必须在: " + pager);
        }
    }

    @Test
    void indexReferencesAssetsByAbsoluteConsolePath() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        // DC3：marked 死依赖已移除（预览降级 textContent）→ 断言「不再引用」而非引用。
        assertFalse(s.contains("/console/marked.min.js"), "marked 死依赖应已移除（预览降级）");
        // 第 155 轮（用户 GUI 反馈「页面完全不对」根因）：CSP script-src self 阻断内联 <script>
        // → 主脚本必须外置为同源外链（否则整页 JS 不执行=死壳）；且禁止残留内联事件属性
        // （同样被 CSP 阻断）与 eval 调用（unsafe-eval 未授权）。
        assertTrue(s.contains("<script src=\"/console/app.js\" defer></script>"), "主脚本必须外置为 app.js（CSP script-src self 合规）");
        // 2026-12-16 批1：模块化拆分组构守卫（主册 §3.4）。
        assertTrue(ConsoleResources.ASSETS.size() >= 27, "ASSETS 白名单 >=27 项（批1 扩容 19 + com-shell 收尾批 22 + COM-05 B4 通知中心 23 + G6 B5 LMS 24 + G6 B5b LMS 深化 26 + COM-12 B4 家长控制治理 UI 27）");
        assertTrue(ConsoleResources.ASSETS.contains("js/core.js") && ConsoleResources.ASSETS.contains("js/shell.js") && ConsoleResources.ASSETS.contains("js/view-sys.js"), "js/ 拆分模块必须在白名单内（否则走 SPA 回退拿不到脚本）");
        // com-shell 收尾批：C6 二维码库 + 首页新模块入白名单（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳）。
        assertTrue(ConsoleResources.ASSETS.contains("qrcode.js"), "qrcode.js（C6 二维码库）须在资产白名单内（/console/qrcode.js 可直出）");
        assertTrue(ConsoleResources.ASSETS.contains("js/view-home-search.js") && ConsoleResources.ASSETS.contains("js/view-home-continue.js"), "com-shell 收尾批首页新模块须在白名单内");
        assertTrue(s.contains("<script src=\"/console/js/core.js\" defer></script>"), "index.html 必须外置拆分模块（js/core.js defer，依赖链首）");
        int coreJsIdx = s.indexOf("/console/js/core.js");
        int appJsIdx = s.indexOf("/console/app.js");
        assertTrue(coreJsIdx > 0 && appJsIdx > coreJsIdx, "js 模块须先于 app.js 引导加载（依赖序）");
        assertFalse(s.contains("<script>"), "不得残留内联 <script>（CSP 阻断=页面死壳）");
        assertFalse(java.util.regex.Pattern.compile("on(click|change)=\"").matcher(s).find(), "不得残留内联事件属性 onclick/onchange（CSP 阻断）");
        String appJs = new String(ConsoleResources.asset("app.js"), StandardCharsets.UTF_8);
        String allJs = allConsoleJs(); // 2026-12-16 批1：拆分后内容断言归属口径
        String readerJs = assetText("js/view-reader.js");
        assertTrue(appJs.contains("bindActions"), "app.js 必须含静态事件委托绑定器（批1：引导层保留，ACTIONS 表在 js/shell.js）");
        assertFalse(allJs.contains("(0, eval)"), "app.js 禁 eval 调用（CSP unsafe-eval 未授权）");
        assertTrue(readerJs.contains("\"/console/epub.min.js\""), "epub 阅读器资产经 view-reader.js 动态加载（批1 归属；DC3 死依赖治理后的设计形态）");
        // 2026-12-16 EPUB 白屏修复固化：epub.js 为 UMD 构建依赖外部 JSZip 解包，缺失时静默解包失败（白屏）。
        assertTrue(readerJs.contains("\"/console/jszip.min.js\""), "epub.js 依赖外部 JSZip 解包，须经 view-reader.js 先行动态加载（批1 归属；2026-12-16 EPUB 白屏修复）");
        assertTrue(ConsoleResources.ASSETS.contains("jszip.min.js"), "jszip.min.js 须在资产白名单内（/console/jszip.min.js 可直出）");
        // com-shell 收尾批：三新资产须 index.html 外链引用（CSP script-src self 合规形态，同既有族）。
        assertTrue(s.contains("<script src=\"/console/qrcode.js\" defer></script>"), "C6 二维码库须外引（defer）");
        assertTrue(s.contains("<script src=\"/console/js/view-home-search.js\" defer></script>")
            && s.contains("<script src=\"/console/js/view-home-continue.js\" defer></script>"), "com-shell 收尾批首页两新模块须外引");
        // 2026-12-16 EPUB CSP 修复固化：CSP connect-src 'self' 拦 blob: 的 fetch/XHR（对照实证：
        // 同一 blob 在 about:blank 可 fetch、/console 被拒），blob URL 交给 ePub() 解包永不完成
        //（book 不 archived、无 iframe、无报错）。EPUB 改直传 Blob（非字符串→openEpub 分支）。
        // iframe src=blob 不受该 CSP 拦截（对照实证 onload 正常），PDF 保留 blob URL。
        assertTrue(readerJs.contains("ePub(content)"), "EPUB 须把 Blob 直传 ePub()（CSP connect-src 'self' 拦 blob: URL fetch；批1：阅读器归 view-reader.js）");
        assertFalse(allJs.contains("ePub(url)"), "EPUB 禁把 blob URL 字符串交给 ePub()（解包被 CSP 拦、永不完成）");
        assertTrue(readerJs.contains("renderEpub(epubContent"), "EPUB 内容须以 Blob 变量传入 renderEpub（批1 归属）");
        // 2026-12-16 进度百分比修复固化：locations 未生成时 percentageFromLocation 恒返 0
        //（实证：跨章翻页 CFI 在变而百分比恒 0%），须在 relocated 后触发生成。
        assertTrue(readerJs.contains("locations.generate(750)"), "进度百分比须生成 locations（未生成时 total=0 恒返 0%；批1 归属 view-reader.js）");
        // V1：视频条目「所属库」列（usability-audit Compare 任务）。
        assertTrue(s.contains("<th data-i18n=\"所属库\">所属库</th>"), "视频条目应有所属库列（usability-audit V1；i18n 后带 data-i18n）");
    }

    /** 2026-12-16 批2：统一组件落地守卫（分册1 六组件）——工厂存在 + 调用侧收编 + 原生对话框归零。 */
    @Test
    void batch2UnifiedComponentsLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        // 1. makeSubnav：七域子导航工厂化，ACTIONS 七动作收敛为通用 sub
        assertTrue(allJs.contains("function makeSubnav("), "makeSubnav 工厂存在（分册1 §1）");
        assertTrue(allJs.contains("domain: \"video\", subnavId: \"videoSubnav\""), "视频域子导航经 makeSubnav 落地");
        assertTrue(allJs.contains("domain: \"music\", subnavId: \"musicSubnav\""), "音乐域子导航经 makeSubnav 落地");
        assertTrue(allJs.contains("domain: \"photos\", subnavId: \"photoSubnav\""), "图片域子导航经 makeSubnav 落地");
        assertTrue(allJs.contains("domain: \"books\", subnavId: \"booksSubnav\""), "书籍域子导航经 makeSubnav 落地");
        assertTrue(allJs.contains("domain: \"learn\", subnavId: \"learnSubnav\""), "学习域子导航经 makeSubnav 落地");
        assertTrue(allJs.contains("domain: \"docs\", subnavId: \"docsSubnav\""), "文档域子导航经 makeSubnav 落地");
        assertTrue(allJs.contains("domain: \"games\", subnavId: \"gamesSubnav\""), "游戏域子导航经 makeSubnav 落地");
        assertTrue(s.contains("data-act=\"sub\" data-domain=\"video\""), "通用 sub 委托接线（视频域）");
        assertFalse(s.contains("data-act=\"vsub\""), "原 vsub 委托不得残留（批2 收敛为通用 sub）");
        assertFalse(allJs.contains("\"vsub\":"), "原 vsub 动作键不得残留（批2 收敛为通用 sub）");
        // 2. makePager pageNav：video 分页收编
        assertTrue(allJs.contains("mode === \"pageNav\""), "makePager pageNav 模式存在（分册1 §2）");
        assertTrue(allJs.contains("videoPager = makePager("), "videoPager 实例存在（分册1 §2）");
        assertTrue(s.contains("id=\"videoPagerBar\""), "video 分页器挂载容器存在（三件套由工厂生成）");
        assertFalse(s.contains("data-act=\"video-page-prev\""), "原手写 video-page-prev 不得残留（批2 工厂接管）");
        assertFalse(s.contains("data-act=\"video-page-next\""), "原手写 video-page-next 不得残留（批2 工厂接管）");
        // 3. renderManageRows + makeFacetManage：三胞胎收编
        assertTrue(allJs.contains("function renderManageRows("), "renderManageRows 存在（分册1 §3）");
        assertTrue(allJs.contains("function makeFacetManage("), "makeFacetManage 存在（分册1 §3）");
        assertTrue(allJs.contains("domain: \"book\", boxId: \"bookFacetManage\"")
                && allJs.contains("domain: \"music\", boxId: \"musicFacetManage\"")
                && allJs.contains("domain: \"video\", boxId: \"videoFacetManage\""), "三域维度管理接入 makeFacetManage");
        // 4. Modal 统一：#albumPwModal 并入 #modal，口令表单动态构建（423 链断言见 indexIsCompleteHtml）
        assertTrue(allJs.contains("const Modal = {"), "Modal 统一模态工厂存在（分册1 §4）");
        assertTrue(allJs.contains("albumPwInput"), "口令输入框经动态构建保留 id（submitAlbumPw 读写链不变）");
        // 5. Dialog：原生 confirm/prompt 归零（Dialog 工厂方法定义行除外）
        assertTrue(allJs.contains("const Dialog = {"), "Dialog 工厂存在（分册1 §5）");
        String noDef = allJs.replaceAll("(?m)^\\s*(async\\s+)?(confirm|prompt)\\s*\\(opts\\)\\s*\\{.*$", "");
        assertFalse(java.util.regex.Pattern.compile("(^|[^.\\w$])(confirm|prompt)\\s*\\(").matcher(noDef).find(),
                "原生 confirm/prompt 调用不得残留（批2 42 处全量替换为 Dialog；计数口径同 scripts/i18n-coverage.js）");
        // 6. EmptyState
        assertTrue(allJs.contains("const EmptyState = {"), "EmptyState 组件存在（分册1 §6）");
    }

    /** 2026-12-16 批3：EmptyState 静态 div 收编 + 尾 init 去重守卫（主册 §7 批3；任务书五项之二/三）。 */
    @Test
    void batch3EmptyStateConsolidationAndInitDedup() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String appJs = new String(ConsoleResources.asset("app.js"), StandardCharsets.UTF_8);
        // 1. EMPTY_STATES 注册表：26 处静态 empty/zero div 收编（行为冻结：id/class/data-i18n/文案与原静态 DOM 一致）
        assertTrue(allJs.contains("const EMPTY_STATES = ["), "EMPTY_STATES 注册表存在（主册 §7 批3）");
        assertTrue(allJs.contains("mountStatic()"), "EmptyState.mountStatic 存在（引导层一次性挂载）");
        assertTrue(appJs.contains("EmptyState.mountStatic()"), "app.js 引导层调用 mountStatic（route() 之前）");
        // 代表 id 抽查（after/afterTable/before 三锚型各取）：注册表在、静态 div 已移出 HTML
        for (String id : new String[]{"photoEmpty", "musicEmpty", "videoItemZero", "readerEmpty", "docTagEmpty", "storageEmpty"}) {
            assertTrue(allJs.contains("id: \"" + id + "\""), "空态注册于 EMPTY_STATES: " + id);
            assertFalse(s.contains("id=\"" + id + "\""), "静态 empty div 已移出 index.html: " + id);
        }
        // 2. 尾 init 去重：keydown/player ended/picker 监听器单次注册（wireGlobalListeners）
        assertTrue(appJs.contains("wireGlobalListeners"), "app.js 一次性全局接线存在（尾 init 去重，主册 §7 批3）");
        assertFalse(allJs.contains("if (open && !m.hasChildNodes()) // 第 177 轮"), "domain-menu 内困入的尾 init 块已移除（批3 去重）");
        assertTrue(allJs.contains("isModalArrowBlocked"), "批2 isModalArrowBlocked 守卫保留（去重不改模态语义）");
    }

    /** 2026-12-16 COM-05 B4（通知中心前端批）：铃铛+面板+30s 轮询+全视图+ASSETS 白名单守卫（设计 §6 前端契约）。 */
    @Test
    void com05NotificationCenterLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        // 1. 铃铛落点：#svcStatus 与域选择器之间（设计 §6.1）
        int svcAt = s.indexOf("id=\"svcStatus\"");
        int notifAt = s.indexOf("id=\"notifBtn\"");
        int domainAt = s.indexOf("id=\"domainBtn\"");
        assertTrue(svcAt > 0 && notifAt > svcAt && domainAt > notifAt,
                "铃铛须落 #svcStatus 与域选择器之间（设计 §6.1 落点；svc=" + svcAt + " notif=" + notifAt + " domain=" + domainAt + "）");
        assertTrue(s.contains("data-act=\"notif-toggle\""), "铃铛开合委托存在（ACTIONS notif-toggle 在 js/shell.js）");
        assertTrue(s.contains("id=\"notifBadge\""), "未读徽标容器存在（unreadCount>0 显示）");
        assertTrue(s.contains("id=\"notifMenu\""), "通知面板容器存在（.dropdown 范式）");
        // 2. 全视图与路由
        assertTrue(s.contains("id=\"view-notifications\""), "通知中心全视图存在（面板「查看全部」落点）");
        assertTrue(allJs.contains("\"notifications\""), "VIEWS 路由表含 notifications（漏项=进入该视图白屏）");
        assertTrue(allJs.contains("#notifications") && allJs.contains("loadNotifications"), "route 分支与 loadNotifications 存在");
        // 3. 六端点契约（信封纪律 body.data.X；com05-impl 定稿）
        assertTrue(allJs.contains("/api/notifications/unread-count"), "unread-count 轮询端点存在（30s 徽标轻量端点）");
        assertTrue(allJs.contains("/api/notifications/read-all"), "read-all 端点存在");
        assertTrue(allJs.contains("confirmed=true"), "清空带 confirmed=true 确认门（后端未确认 400 契约）");
        assertTrue(allJs.contains("/read\"") && allJs.contains("method: \"POST\""), "单条已读 POST 存在（幂等）");
        // 4. 30s 轮询与可见性优化
        assertTrue(allJs.contains("POLL_MS = 30000"), "30s 轮询间隔存在（设计 §6.2 首版轮询）");
        assertTrue(allJs.contains("document.hidden"), "页面隐藏暂停轮询（visibility 优化）");
        // 5. 模块与白名单
        assertTrue(ConsoleResources.ASSETS.contains("js/view-notifications.js"), "通知模块须在资产白名单内（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳）");
        assertTrue(s.contains("<script src=\"/console/js/view-notifications.js\" defer></script>"), "通知模块须外引（defer，CSP script-src self 合规形态）");
        // 6. i18n 键（设计 §6.3：zh-CN/en 双块；en 经 scripts/i18n-dict-append.js 追加）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"top.notif", "notif.title", "notif.readAll", "notif.unreadOnly", "notif.severity.critical", "notif.category.vision"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-16 G6 B5（LMS 课程子导航前端批）：第四子导航「课程」+ 面板 + ASSETS/外引 + 端点契约 + i18n 键（蓝图分册1 §5）。 */
    @Test
    void lmsCoursesSubnavLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String lmsJs = assetText("js/view-lms.js");
        // 1. 模块与白名单（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳）
        assertTrue(ConsoleResources.ASSETS.contains("js/view-lms.js"), "LMS 课程视图须在资产白名单内");
        assertTrue(s.contains("<script src=\"/console/js/view-lms.js\" defer></script>"), "LMS 课程视图须外引（defer，CSP script-src self 合规形态）");
        // 2. 子导航与面板（动态 DOM；index.html 静态子导航表零改动——com05-frontend 先例）
        assertTrue(lmsJs.contains("learnSubnavLms"), "第四子导航按钮动态生成");
        assertTrue(lmsJs.contains("learnLms"), "课程面板容器存在");
        assertTrue(lmsJs.contains("LEARN_SUB_CFG"), "面板注册复用 learn 子导航工厂配置（domain-learn.js 导出）");
        assertTrue(allJs.contains("key === \"lms\""), "LEARN_SUB_CFG.onShow lms 分支存在（懒加载钩子）");
        // 3. 端点契约（信封纪律 body.data.X；B2/B3 已交付端点族）
        assertTrue(lmsJs.contains("/api/learn/courses"), "课程列表/详情/创建端点存在");
        assertTrue(lmsJs.contains("/enroll"), "报名端点存在");
        assertTrue(lmsJs.contains("/progress"), "课时三态进度端点存在");
        assertTrue(lmsJs.contains("/publish"), "发布端点存在（422 missing[] 提示）");
        assertTrue(lmsJs.contains("/members"), "课程成员端点存在");
        assertTrue(lmsJs.contains("/assignments") && lmsJs.contains("/exams"), "作业/考试入口端点存在");
        // 4. i18n 键（zh-CN/en 双块；en 经 scripts/i18n-dict-append.js 追加，zh 块手工）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"lms.title", "lms.status.draft", "lms.prog.completed", "lms.kind.assignment", "lms.role.teacher"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-16 G6 B5b（LMS 深化批）：结构编辑/作业批改/考试尝试——ASSETS 扩容 24→26 + 外引 + 端点契约 + i18n 键。 */
    @Test
    void lmsB5bDeepeningLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        // 1. 模块与白名单（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳）
        assertTrue(ConsoleResources.ASSETS.contains("js/view-lms-edit.js"), "B5b 结构编辑/批改视图须在资产白名单内");
        assertTrue(ConsoleResources.ASSETS.contains("js/view-lms-exam.js"), "B5b 考试尝试视图须在资产白名单内");
        assertTrue(ConsoleResources.ASSETS.size() >= 26, "ASSETS 白名单 >=26 项（G6 B5b LMS 深化批 26）");
        assertTrue(s.contains("<script src=\"/console/js/view-lms-edit.js\" defer></script>"), "B5b 编辑视图须外引（defer，CSP script-src self 合规形态）");
        assertTrue(s.contains("<script src=\"/console/js/view-lms-exam.js\" defer></script>"), "B5b 考试视图须外引（defer，CSP script-src self 合规形态）");
        // 2. 端点契约（信封纪律 body.data.X；B2/B3 已交付端点族实读）
        String editJs = assetText("js/view-lms-edit.js");
        String examJs = assetText("js/view-lms-exam.js");
        assertTrue(editJs.contains("/chapters"), "章节 CRUD 端点存在");
        assertTrue(editJs.contains("/lessons"), "课时 CRUD 端点存在");
        assertTrue(editJs.contains("/resources"), "课时资源引用端点存在");
        assertTrue(editJs.contains("/submissions"), "提交列表/批改端点存在");
        assertTrue(examJs.contains("/attempts"), "尝试端点存在");
        assertTrue(examJs.contains("/answers"), "答卷端点存在");
        assertTrue(examJs.contains("/grade"), "评分端点存在");
        // 3. B5 入口接线（课程详情三按钮 + 状态访问器）
        String lmsJs = assetText("js/view-lms.js");
        assertTrue(lmsJs.contains("openLmsStructure") && lmsJs.contains("openLmsSubmissions") && lmsJs.contains("openLmsExam"), "课程详情 B5b 三入口接线存在");
        assertTrue(lmsJs.contains("currentCourseId") && lmsJs.contains("currentDetail"), "B5b 状态访问器导出存在（harness 无参回退）");
        // 4. i18n 键（zh-CN/en 双块）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"lms.e.editStructure", "lms.g.submissions", "lms.x.takeExam", "lms.x.qKind.single_choice", "lms.g.status.returned"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-16 COM-12 B4（家长控制治理 UI 批）：#view-parental 全视图 + 四区块 + ASSETS 白名单 26→27 + 端点契约 + i18n 键（设计分册2 §5）。 */
    @Test
    void com12ParentalGovernanceLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String parentalJs = assetText("js/view-parental.js");
        // 1. 模块与白名单（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳）
        assertTrue(ConsoleResources.ASSETS.contains("js/view-parental.js"), "家长控制治理 UI 须在资产白名单内");
        assertTrue(ConsoleResources.ASSETS.size() >= 27, "ASSETS 白名单 >=27 项（COM-12 B4 家长控制治理 UI 批 27）");
        assertTrue(s.contains("<script src=\"/console/js/view-parental.js\" defer></script>"), "家长控制治理 UI 须外引（defer，CSP script-src self 合规形态）");
        // 2. 全视图与路由（用户菜单入口 + shell.js VIEWS/route 接线，#notifications 先例形态）
        assertTrue(s.contains("id=\"view-parental\""), "家长控制全视图存在");
        assertTrue(s.contains("data-view=\"parental\""), "用户菜单家长控制入口存在");
        assertTrue(allJs.contains("\"parental\""), "VIEWS 路由表含 parental（漏项=进入该视图白屏）");
        assertTrue(allJs.contains("#parental") && allJs.contains("loadParental"), "route 分支与 loadParental 存在");
        // 3. 四区块与端点契约（信封纪律 body.data.X；B2/B3 端点族实读）
        assertTrue(parentalJs.contains("/api/parental/family-children"), "family_child 管理端点存在（B3 设计补强）");
        assertTrue(parentalJs.contains("/api/parental/policies"), "策略 CRUD/PIN 端点存在（B2）");
        assertTrue(parentalJs.contains("/api/parental/usage"), "使用报告端点存在（B3）");
        assertTrue(parentalJs.contains("/api/parental/ratings"), "分级管理端点存在（B3）");
        assertTrue(parentalJs.contains("pinSet"), "PIN 红线：只显 pinSet 布尔（明文/哈希永不回显）");
        // 4. i18n 键（zh-CN/en 双块；en 经 scripts/i18n-dict-append.js 追加，zh 块手工）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"top.parental", "parental.title", "parental.enabled", "parental.rating.1", "parental.usageEmpty", "parental.ratingsEmpty"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-16 LRN-10 L3（学习督导区块五批）：js/view-supervision.js 新文件 + ASSETS 27→28 + 外引 +
     *  督导端点契约 + view-parental 钩子 + app.js 别名 + i18n 键（设计分册2 §3/§5；区块五因 view-parental
     *  722/800 行余量不足改新文件批——接线四处先例=view-lms/view-parental）。 */
    @Test
    void lrn10SupervisionLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String supervisionJs = assetText("js/view-supervision.js");
        String parentalJs = assetText("js/view-parental.js");
        // 1. 模块与白名单（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳）
        assertTrue(ConsoleResources.ASSETS.contains("js/view-supervision.js"), "学习督导视图须在资产白名单内");
        assertTrue(ConsoleResources.ASSETS.size() >= 28, "ASSETS 白名单 >=28 项（LRN-10 L3 学习督导区块五批 28）");
        assertTrue(s.contains("<script src=\"/console/js/view-supervision.js\" defer></script>"), "学习督导视图须外引（defer，CSP script-src self 合规形态）");
        // 2. 端点契约（信封纪律 body.data.X；L2 督导端点实读形状）
        assertTrue(supervisionJs.contains("/api/learn/supervision"), "督导端点存在（L2 GET /api/learn/supervision）");
        assertTrue(supervisionJs.contains("body.data") || supervisionJs.contains("body && body.data"), "信封纪律：数据在 body.data 下（fe-fm 教训）");
        assertTrue(supervisionJs.contains("parentalSupervisionResult"), "结果区容器存在");
        // 3. 区块五落点与接线（view-parental loadParental 钩子 + app.js 别名）
        assertTrue(parentalJs.contains("HX.supervision") && parentalJs.contains("loadSupervision"),
                "view-parental loadParental 须钩子调用 HX.supervision.loadSupervision（区块五随视图加载）");
        assertTrue(allJs.contains("loadSupervision") && allJs.contains("renderSupervisionUsage"),
                "app.js 别名表须暴露督导入口（harness fns/probes 解析先例）");
        // 4. i18n 键（zh-CN/en 双块；en 经 scripts/i18n-dict-append.js 追加，zh 块手工）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"parental.supervision.title", "parental.supervision.overdue", "parental.supervision.notSubmitted", "parental.supervision.bestScore"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-16 LRN-09（成绩簿区块六批）：view-supervision.js 同文件落点（295/800 行余量足，不新建文件/不改 ASSETS）+
     *  成绩簿端点契约 + scoringCriteria 留痕 + view-parental 钩子 + app.js 别名 + i18n 键（卷3 LRN-09）。 */
    @Test
    void lrn09GradebookLanded() {
        String allJs = allConsoleJs();
        String supervisionJs = assetText("js/view-supervision.js");
        String parentalJs = assetText("js/view-parental.js");
        // 1. 端点契约（信封纪律 body.data.X；L2 成绩簿端点实读形状）
        assertTrue(supervisionJs.contains("/api/learn/gradebook"), "成绩簿端点存在（GET /api/learn/gradebook）");
        assertTrue(supervisionJs.contains("body && body.data"), "信封纪律：数据在 body.data 下（fe-fm 教训）");
        assertTrue(supervisionJs.contains("parentalGradebookResult"), "结果区容器存在");
        // 2. 计分口径留痕展示（scoringCriteria="highest" 默认最高；产品可配其他口径时扩展）
        assertTrue(supervisionJs.contains("scoringCriteria"), "scoringCriteria 留痕展示存在");
        assertTrue(supervisionJs.contains("parental.gradebook.highest"), "最高口径文案键存在");
        // 3. 区块六落点与接线（view-parental loadParental 钩子 + app.js 别名；同文件落点无 ASSETS 变更）
        assertTrue(parentalJs.contains("HX.supervision") && parentalJs.contains("loadGradebook"),
                "view-parental loadParental 须钩子调用 HX.supervision.loadGradebook（区块六随视图加载）");
        assertTrue(allJs.contains("loadGradebook") && allJs.contains("renderGradebookTrend"),
                "app.js 别名表须暴露成绩簿入口（harness fns/probes 解析先例）");
        // 4. i18n 键（zh-CN/en 双块；en 经 scripts/i18n-dict-append.js 追加，zh 块手工）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"parental.gradebook.title", "parental.gradebook.scoringCriteria", "parental.gradebook.highest", "parental.gradebook.trendTitle", "parental.gradebook.totalsTitle"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-17 其他域 P0 批（书籍阅读器目录/高亮 + 音乐最近播放）：js/reader-annotate.js + js/music-history.js
     *  新文件 + ASSETS 29→31 + 外引 + view-reader 钩子 + 端点契约 + app.js 别名 + i18n 键
     *  （接线先例=KTV 批 music-ktv.js 新文件批；调研报告 §一/§七 P0）。 */
    @Test
    void otherDomainsP0Landed() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String annotateJs = assetText("js/reader-annotate.js");
        String historyJs = assetText("js/music-history.js");
        String readerJs = assetText("js/view-reader.js");
        // 1. 模块与白名单（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳）
        assertTrue(ConsoleResources.ASSETS.contains("js/reader-annotate.js"), "阅读器目录/高亮模块须在资产白名单内");
        assertTrue(ConsoleResources.ASSETS.contains("js/music-history.js"), "音乐最近播放模块须在资产白名单内");
        assertTrue(ConsoleResources.ASSETS.size() >= 31, "ASSETS 白名单 >=31 项（其他域 P0 批 31）");
        assertTrue(s.contains("<script src=\"/console/js/reader-annotate.js\" defer></script>"), "阅读器目录/高亮模块须外引");
        assertTrue(s.contains("<script src=\"/console/js/music-history.js\" defer></script>"), "音乐最近播放模块须外引");
        assertTrue(s.contains("id=\"musicHistoryBtn\""), "音乐最近播放入口按钮须在（#musicBrowse 工具条）");
        // 2. 阅读器钩子（view-reader.js renderEpub 尾部一行增量；阅读链行为冻结）
        assertTrue(readerJs.contains("HX.readerAnnotate") && readerJs.contains("onEpubReady"),
                "view-reader 须钩子调用 HX.readerAnnotate.onEpubReady（目录/高亮增量触点）");
        // 3. 端点契约（信封纪律 body.data；笔记=BookMarksEndpoints 已在役，历史=MusicPlaybackEndpoints）
        assertTrue(annotateJs.contains("/notes") && annotateJs.contains("body.data"), "笔记端点调用与信封纪律存在");
        assertTrue(historyJs.contains("/api/music/playback/history") && historyJs.contains("body.data"), "播放历史端点与信封纪律存在");
        // 4. app.js 别名表（harness fns/probes 解析先例）
        assertTrue(allJs.contains("loadMusicHistory") && allJs.contains("renderReaderToc"),
                "app.js 别名表须暴露最近播放/目录渲染入口");
        // 5. i18n 键（zh-CN/en 双块；en 经 scripts/i18n-dict-append.js 追加，zh 块手工）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"目录", "最近播放", "高亮笔记", "暂无目录", "播放器未就绪"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-17 第278轮·界面整备批（列表平铺切换 + 对象存储可见性 + 按钮轻审）：js/view-mode.js + js/music-tiles.js +
     *  js/docs-tiles.js 新文件（domain-music 794/800、domain-docs 763/800 余量不足→新文件批）+ ASSETS 32→36
     *  （含 js/view-lms-list.js LRN-01 批漏挂白名单修复）+ 外引 + 四域 [列表|平铺] 切换与容器 +
     *  对象存储卡移设置页首卡（用户口径③）+ i18n「列表」键。 */
    @Test
    void round278ViewModeAndStorageVisibility() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        // 1. 新模块与白名单（否则 /console/{path} 走 SPA 回退拿不到脚本=死壳；view-lms-list=LRN-01 批漏挂修复）
        for (String p : new String[] {"js/view-mode.js", "js/music-tiles.js", "js/docs-tiles.js", "js/view-lms-list.js"}) {
            assertTrue(ConsoleResources.ASSETS.contains(p), "第278轮: " + p + " 须在资产白名单内");
            assertTrue(s.contains("<script src=\"/console/" + p + "\" defer></script>"), "第278轮: " + p + " 须外引");
        }
        assertTrue(ConsoleResources.ASSETS.size() >= 36, "ASSETS 白名单 >=36 项（第278轮界面整备批 36：32 + view-lms-list 修复 + 3 新增）");
        // 2. 四域列表平铺切换（用户口径①；photos 域保持既有网格/列表切换）+ 平铺容器
        for (String d : new String[] {"video", "music", "books", "docs"}) {
            assertTrue(s.contains("hx-view-toggle\" data-domain=\"" + d + "\"") && s.contains("data-viewmode=\"flat\""),
                    "第278轮: " + d + " 域须有 [列表|平铺] 切换");
        }
        assertTrue(s.contains("id=\"videoTileGrid\"") && s.contains("id=\"musicTileGrid\"")
                && s.contains("id=\"bookTileGrid\"") && s.contains("id=\"docsTileGrid\""), "第278轮: 四域平铺容器齐备");
        assertTrue(allJs.contains("hermitix_view_") && allJs.contains("useFlat"), "平铺持久化与模式判定存在（js/view-mode.js）");
        // 3. 对象存储卡移设置页首卡（用户口径③「对象存储的设置现在还看不到」）：功能零改动——卡 id/表单/表格保留，仅 grid2 内位置移至首
        int storageAt = s.indexOf("id=\"storageCard\"");
        int accountAt = s.indexOf("data-i18n=\"settings.account\"");
        assertTrue(storageAt > 0 && accountAt > 0 && storageAt < accountAt, "第278轮: 对象存储卡为设置页首卡");
        assertTrue(s.contains("id=\"storageTable\"") && s.contains("data-act=\"sp-create\""), "第278轮: 对象存储卡移动后表单/表格保留（功能零改动）");
        // 4. i18n「列表」键（zh/en 双块；「平铺」键已有）
        String i18n = assetText("i18n.js");
        assertTrue(i18n.contains("\"列表\""), "i18n 词典含「列表」键");
    }

    /** 2026-12-17 第280轮·全局chrome修复批（用户总括口径「所有的界面都要修复类似问题」）：R1 六域统计卡 inline 化 +
     *  R2 五处独立小行合并 + R2 行钮收编（js/row-overflow.js 新文件，ASSETS 36→37）+ R4 四处卡片化 +
     *  photoSelPromptMove 分类选择器（photos-ux 决策点4 补刀）。审计事实源=.localdata/chrome-audit-280.md。 */
    @Test
    void round280ChromeFixLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        // 1. R1 六域统计卡 inline 化：id 保留（renderDomainStats 写入锚点/Test:124 不破）+ head-inline 覆盖类；
        //    基础 .stat-strip 规则保留（第228轮锚 Test:208 不破），仅高特异性覆盖为 inline 小字形态
        for (String id : new String[] {"musicStats", "booksStats", "videoStats", "docsStats", "gamesStats", "learnStats"}) {
            assertTrue(s.contains("class=\"stat-strip head-inline\" id=\"" + id + "\""), "第280轮 R1: " + id + " 须 inline 化（head-inline）");
        }
        assertTrue(s.contains(".stat-strip { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));"), "第228轮 .stat-strip 基础规则保留（第280轮只覆盖不删除）");
        assertTrue(s.contains(".page-head > .stat-strip.head-inline"), "第280轮 R1: head-inline 覆盖规则存在");
        // 2. R2 行合并：音乐卡标题行（仅含 toggler 的独立行并入）+ games 详情返回钮入工具行（默认隐藏·显隐按详情态）
        assertTrue(s.contains("class=\"card-head-row\""), "第280轮 R2: 音乐曲目卡标题行须合并单行");
        assertTrue(s.contains("id=\"gameDetailBackBtn\"") && s.contains("data-act=\"game-detail-back\""), "第280轮 R2: 游戏详情返回钮须在工具行（data-act 委托不变）");
        assertTrue(allJs.contains("gameDetailBackBtn"), "第280轮 R2: 详情返回钮显隐逻辑存在（domain-games.js）");
        assertTrue(allJs.contains("lmsMsg") && !allJs.contains("panel.appendChild(msg)"), "第280轮 R2: LMS msg 行须并入 page-actions（独立行删除）");
        // 3. R2 行钮收编：row-overflow.js 新文件四件套接线 + books/video 行用溢出菜单、music 行保留 openTrackMore（菜单扩容）
        assertTrue(ConsoleResources.ASSETS.contains("js/row-overflow.js"), "第280轮: js/row-overflow.js 须在资产白名单内");
        assertTrue(s.contains("<script src=\"/console/js/row-overflow.js\" defer></script>"), "第280轮: js/row-overflow.js 须外引");
        assertTrue(ConsoleResources.ASSETS.size() >= 37, "ASSETS 白名单 >=37 项（第280轮 chrome 修复批 37）");
        assertTrue(allJs.contains("A.mkRowMoreBtn = HX.rowOverflow.mkRowMoreBtn"), "app.js 别名表须暴露 mkRowMoreBtn（harness probes 解析先例）");
        assertTrue(allJs.contains("mkRowMoreBtn("), "行钮收编: books/video 行须用溢出菜单助手");
        // 第286轮测试侧修正（申报）：285 轮修复 3 将 toggleFavorite 改三参（favHint 取消收藏可达性），
  // 旧断言两参子串过时致 HEAD 既有红；对齐既验行为（E2E music 收藏增删点绿证三参语义）。
  assertTrue(allJs.contains("toggleFavorite(id, null,"), "行钮收编: music openTrackMore 菜单须含收藏项（行内收藏钮已移除·三参 favHint 形态）");
        // 4. R4 卡片化：限定 id 网格规则（photos-ux 批 D 项先例形态；共用类与 .cm-row 结构不动·shell.js 禁动）
        //    第283轮列表平铺覆盖补全：歌单/想读清单改 [列表|平铺] 切换 → 卡片化规则 .flat 容器类限定（默认平铺=现状不变）；
        //    facet 管理树/LMS 课程卡仍常卡片化（判定不补切换，批回报披露）。
        for (String sel : new String[] {"#playlistManageList.flat", "#booksWantsList.flat", "#musicFacetManage"}) {
            assertTrue(s.contains(sel + " {") || s.contains(sel + ","), "第280轮 R4（第283轮 .flat 限定）: " + sel + " 卡片化规则存在");
        }
        assertTrue(s.contains("#lmsList {"), "第280轮 R4: #lmsList 卡片化规则存在");
        // 5. R3 补刀：批量「移动到分类」名称输入 prompt → 分类选择器（pickAlbumDialog 同款；错名断流消除）
        assertTrue(allJs.contains("pickCatDialog"), "第280轮: 分类选择器 pickCatDialog 存在");
        assertFalse(allJs.contains("张移动到分类（输入分类名）"), "第280轮: 旧名称输入 prompt 文案不得残留");
        // 6. i18n 键（zh/en 双块；新键双块同加，photos-ux 批先例）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"更多操作", "属性", "挂分类", "移入库", "加入歌单", " 张移动到分类", "暂无分类，请先在左侧创建分类"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-17 第281轮·照片查看器批（用户口径「点了图片之后图片应该放大展示而不是变暗 在中间一点点的位置」）：
     *  js/photo-viewer.js 新文件（专用全视口灯箱，ASSETS 37→38）+ #photoViewer 静态 DOM + showDetail 改接离开共享模态 +
     *  共享模态（.modal/.modal-mask/.modal-panel/openModal）零改动（相册密码/选择器/注释模态行为不变）。 */
    @Test
    void round281PhotoViewerLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        // 1. 四件套接线：ASSETS 白名单 + 外引 + app.js 别名 + harness probes（见 render-harness.js 第281轮块）
        assertTrue(ConsoleResources.ASSETS.contains("js/photo-viewer.js"), "第281轮: js/photo-viewer.js 须在资产白名单内");
        assertTrue(s.contains("<script src=\"/console/js/photo-viewer.js\" defer></script>"), "第281轮: js/photo-viewer.js 须外引");
        assertTrue(ConsoleResources.ASSETS.size() >= 38, "ASSETS 白名单 >=38 项（第281轮照片查看器批 38）");
        assertTrue(allJs.contains("A.pvShow = HX.photoViewer.show"), "app.js 别名表须暴露 pvShow（harness fns/probes 解析先例）");
        // 2. 专用查看器层：独立 DOM（非共享模态）+ 图片主角化（94vw×88vh contain 居中）+ 近黑背景 + z-index:70
        assertTrue(s.contains("id=\"photoViewer\""), "第281轮: #photoViewer 查看器层须存在");
        assertTrue(s.contains("id=\"pvStage\"") && s.contains(".pv-stage img { max-width: 94vw; max-height: 88vh; object-fit: contain;"), "第281轮: 图片主角化规则（94vw×88vh contain 居中）");
        assertTrue(s.contains("z-index: 70"), "第281轮: 查看器 z-index:70（高于 topbar 20/toast 60/slideshow 55）");
        assertTrue(s.contains("rgba(0, 0, 0, .92)"), "第281轮: 近黑背景（非旧 62% 暗遮罩）");
        // 3. showDetail 改接：渲染逻辑移入查看器层，图片域不再触碰共享模态
        assertTrue(allJs.contains("HX.photoViewer.show"), "showDetail 须改接 HX.photoViewer.show");
        String photosJs = assetText("js/domain-photos.js");
        assertFalse(photosJs.contains("openModal()"), "domain-photos.js 不得再调 openModal（共享模态已改接）");
        assertFalse(photosJs.contains("modalBody"), "domain-photos.js 不得再触碰 #modalBody（共享模态已改接）");
        // 4. 共享模态零改动：.modal/.modal-mask/.modal-panel/openModal 原样在用（相册密码/选择器/注释模态/属性面板）
        assertTrue(s.contains(".modal { position: fixed; inset: 0; z-index: 50;"), "共享模态 .modal 规则保留（零改动）");
        assertTrue(allJs.contains("function openModal()") && allJs.contains("Modal.open("), "共享模态 openModal/Modal.open 保留（相册密码等仍在用）");
        // 5. 键盘：开启挂/关闭卸（防泄漏；Esc 关闭 + ←→ 复用 lbGo）
        assertTrue(allJs.contains("addEventListener(\"keydown\", PV_ON_KEY)") && allJs.contains("removeEventListener(\"keydown\", PV_ON_KEY)"), "查看器键盘监听开启挂/关闭卸（防泄漏）");
        // 6. i18n 键（zh/en 双块；新键双块同加，photos-ux 批先例）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"上一张", "下一张", "照片查看器"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
        // 7. 范围追加（用户 22:44 截图口径「上面还是浪费了很大的空间，把图片列表的展示位置挤的太小了」）：
        //    追加1=照片格 auto-fill→auto-fit（空轨道坍缩，少图大格）minmax 150→220px（窄屏 120→160px 同口径）；
        //    追加2=page-head 独立行删除，h1+描述并入 ctx-head 工具行 ctx-left（i18n 键不变）。
        assertTrue(s.contains(".photo-grid { display: grid; gap: var(--sp-3); grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); }"), "第281轮追加1: 照片格生效规则 auto-fit minmax(220px,1fr)");
        assertTrue(s.contains(".photo-grid { grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); }"), "第281轮追加1: 窄屏覆盖 auto-fit minmax(160px,1fr)");
        assertTrue(s.contains("<h1 class=\"ctx-title\" data-i18n=\"nav.photos\">图片</h1>"), "第281轮追加2: h1 并入 ctx-left（小字重 .ctx-title）");
        // 第282轮（用户口径「界面上不要加注释」+ delivery-flow-gate R4）：ctx-desc 解释行删除（原第281轮追加2断言随文案一并退役）。
        assertFalse(s.contains("ctx-desc"), "第282轮：ctx-desc 描述行不得残留");
        assertFalse(s.contains("<div class=\"page-head\">\n          <h1 data-i18n=\"nav.photos\">图片</h1>"), "第281轮追加2: photos 视图 page-head 独立行须删除");
    }

    /** 2026-12-17 第281轮·侧栏创建流批（用户口径两条：①「创建相册应该也是通过左侧的导航栏进行创建」
     *  ②「创建分类输入框应该出现在要创建的位置而不是上方」）：js/sidebar-create.js 新文件（ASSETS 38→39）+
     *  相册组头 ＋ 静态按钮 + 相册行/分类行 ＋ 内联接线（cat-new-under 顶部表单触发退役）+ createAlbum 返回值。 */
    @Test
    void round281SidebarCreateLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        // 1. 四件套接线：ASSETS 白名单 + 外引 + app.js 别名 + harness probes（见 render-harness.js 第281轮块）
        assertTrue(ConsoleResources.ASSETS.contains("js/sidebar-create.js"), "第281轮: js/sidebar-create.js 须在资产白名单内");
        assertTrue(s.contains("<script src=\"/console/js/sidebar-create.js\" defer></script>"), "第281轮: js/sidebar-create.js 须外引");
        assertTrue(ConsoleResources.ASSETS.size() >= 39, "ASSETS 白名单 >=39 项（第281轮侧栏创建流批 39）");
        assertTrue(allJs.contains("A.scOpenAlbumEditor = HX.sidebarCreate.openAlbumEditor"), "app.js 别名表须暴露 scOpenAlbumEditor");
        // 2. 侧栏建相册（用户口径①）：组头 ＋ 静态按钮 + 组标题 data-i18n 移入内层 span（i18n.apply textContent 替换会吞按钮）
        assertTrue(s.contains("id=\"albumGroupAdd\""), "第281轮: #albumGroupAdd 组头建相册按钮须存在");
        assertTrue(s.contains("<span data-i18n=\"相册\">相册</span>"), "第281轮: 相册组标题 data-i18n 须移入内层 span");
        // 3. 分类内联创建（用户口径②）：相册行/分类行 ＋ 直连 HX.sidebarCreate；旧 cat-new-under 顶部表单触发退役
        /* 第290轮·侧栏折叠批：侧栏树渲染自 domain-photos.js 移至 js/photo-sidebar-tree.js（786/800 行数铁律拆块）——
         * ＋接线/data-subtree 归属断言随迁移（断言语义不变，仅文件归属更新）。 */
        String treeJs = assetText("js/photo-sidebar-tree.js");
        assertTrue(treeJs.contains("HX.sidebarCreate.openCatUnderAlbum"), "相册行 ＋ 须接 HX.sidebarCreate.openCatUnderAlbum");
        assertTrue(treeJs.contains("HX.sidebarCreate.openCatUnderCategory"), "分类行 ＋ 须接 HX.sidebarCreate.openCatUnderCategory");
        assertFalse(treeJs.contains("setAttribute(\"data-act\", \"cat-new-under\")"), "photo-sidebar-tree.js 不得再设置旧 cat-new-under 顶部表单触发（注释提及不罚）");
        assertTrue(treeJs.contains("data-subtree"), "相册子树容器须带 data-subtree 供内联创建局部刷新定位");
        // 4. 内联创建逻辑：新文件三入口函数 + Enter/Esc/失焦语义
        String scJs = assetText("js/sidebar-create.js");
        assertTrue(scJs.contains("openAlbumEditor") && scJs.contains("openCatUnderAlbum") && scJs.contains("openCatUnderCategory"), "sidebar-create.js 三入口函数");
        assertTrue(scJs.contains("\"Enter\"") && scJs.contains("\"Escape\"") && scJs.contains("blur"), "内联输入 Enter 提交/Esc 取消/失焦取消");
        // 5. createAlbum 返回值（内联输入框依此决定成功关闭/失败保留；既有 data-act 调用方忽略返回值）
        String albumsJs = assetText("js/domain-photos-albums.js");
        assertTrue(albumsJs.contains("return true") && albumsJs.contains("return false"), "createAlbum 须返回成功标志");
        // 6. i18n 键（zh/en 双块；新键双块同加，photos-ux 批先例）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"新相册名", "在此分类下新建子分类"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-17 第282轮·全功能可用性根治批（用户口径三连：无法新建相册/界面不要加注释/交付功能完全不能用）：
     *  ① sidebar-create.js createAlbum 断点修复（命名空间调用+守卫+静默 catch 清零）；② domain-photos.js
     *  loadCategoryManage extras 未定义变量修复 + 上传直传旁路；③ 解释性文案/注释清除（R4）；④ live 状态容器保留。 */
    @Test
    void round282AvailabilityRootFixLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String scJs = assetText("js/sidebar-create.js");
        String photosJs = assetText("js/domain-photos.js");
        String viewerJs = assetText("js/photo-viewer.js");
        // 1. 断点修复：createAlbum 命名空间调用+前置守卫（裸调用=ReferenceError 同型缺陷，delivery-flow-gate R3）
        assertTrue(scJs.contains("HX.photos.createAlbum"), "第282轮: sidebar-create 须命名空间调用 HX.photos.createAlbum");
        assertTrue(scJs.contains("typeof HX.photos.createAlbum"), "第282轮: createAlbum 调用须有前置 typeof 守卫（缺失→toast 明确报错）");
        assertFalse(scJs.contains("return await createAlbum()"), "第282轮: createAlbum 裸调用形态不得残留");
        // 2. 静默 catch 清零（R2）：openEditor/scSubmitCategory/scRefreshSubtree 的 catch 全部 toast 反馈
        assertFalse(scJs.contains("catch (err) {}"), "第282轮: sidebar-create 静默 catch 不得残留");
        assertFalse(scJs.contains("catch (e) {}"), "第282轮: sidebar-create 静默 catch 不得残留");
        assertTrue(scJs.contains("操作失败"), "第282轮: catch 路径须 toast 报错（操作失败文案）");
        assertTrue(scJs.contains("editorOpen"), "第282轮: 编辑器开闭状态访问器（流程探针断言用）");
        // 3. domain-photos.js：loadCategoryManage extras 未定义变量修复 + 上传直传旁路 + title→aria-label
        // 第282轮: loadCategoryManage extras 回调内未定义变量 x 引用已修（renderCategoryTree 内 x 为合法 forEach 参数，
        // 故按出现次数断言：全文件仅余 1 处合法 x.photoCount；运行态回归由 render-harness loadCategoryManage fn 双阶段承担）。
        /* 第290轮·侧栏折叠批：renderCategoryTree/树行 ＋ 已随拆块移至 js/photo-sidebar-tree.js——
         * x.photoCount 计数与树行 ＋ title 断言随迁移（断言语义不变，仅文件归属更新）。 */
        String treeJs = assetText("js/photo-sidebar-tree.js");
        assertEquals(1, treeJs.split("x.photoCount", -1).length - 1, "第282轮: x.photoCount 仅余 renderCategoryTree 合法参数 1 处（extras 回调内未定义变量形态不得残留；第290轮随树函数迁至 photo-sidebar-tree.js）");
        assertTrue(photosJs.contains("r.cat && r.cat.photoCount"), "第282轮: extras 计数须按 renderManageRows 契约读 r.cat.photoCount");
        assertTrue(photosJs.contains("bindPhotoUploadDirect"), "第282轮: 上传按钮静态直连旁路 photo-upload-pick 旧门槛存在（无分类路径 UI 可达）");
        assertFalse(treeJs.contains("cadd.title =") || treeJs.contains("plus.title ="), "第282轮: 树行 ＋ 的 title 悬浮提示改 aria-label（R4；第290轮随树函数迁至 photo-sidebar-tree.js）");
        assertFalse(photosJs.contains("btn.title = photoCategoryId"), "第282轮: 上传按钮 title 解释行删除（R4）");
        // 4. 查看器批注 chrome 删除（R4）：只留 ✕/‹›/计数/文件名
        assertFalse(viewerJs.contains("pvAnno"), "第282轮: 查看器批注 chip/面板逻辑不得残留");
        assertFalse(s.contains("pvAnnoBtn") || s.contains("pvAnnoPanel"), "第282轮: 查看器批注 DOM 不得残留");
        // 5. 解释性/关系性/教学性文案清除（R4 普查执行项）
        for (String gone : new String[] {"相册是一级目录", "照片直接入库，相册与分类可后补", "凭据在服务端保存", "各域共用的存储配置", "点表格行「编辑」可修改", "新建时选定后", "照片加入相册：勾选照片后点加入相册", "扫描把对象存储中已有的图片文件同步入库"}) {
            assertFalse(s.contains(gone), "第282轮: 解释性文案不得残留: " + gone);
        }
        assertFalse(s.contains("title=\"新建相册\""), "第282轮: 组头 ＋ 的 title 悬浮提示删除（留 aria-label）");
        assertTrue(s.contains("id=\"albumGroupAdd\" data-i18n-attr=\"aria-label:新建相册\""), "第282轮: 组头 ＋ 改 aria-label（i18n 翻译保留）");
        // 6. live 状态容器保留（JS 写入点：上传进度/ROM 下载链接——只清解释性初始文案，不删元素）
        assertTrue(s.contains("id=\"musicUpMsg\"") && s.contains("id=\"romInfo\""), "第282轮: live 状态容器 musicUpMsg/romInfo 保留（JS 写入点）");
    }

    /** 2026-12-18 第283轮·全页清扫批（goal 第283轮重派）：A 解释性文案清除（R4 裁决=删）+ B chrome 口径延续 + C 列表平铺覆盖补全
     *  + D 用户动作静默 catch 清零（R2）+ E 流级探针覆盖（R1；四环实跑见 render-harness.js 第283轮块）。 */
    @Test
    void round283PageSweepBatch() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String lfJs = assetText("js/list-flat.js");
        // A. 解释性/关系性/教学性文案清除（R4 裁决=删；键盘功能保留——app.js keydown/slideshowKey 未动）
        for (String gone : new String[] {"按艺术家与专辑浏览曲库，点击即播", "曲目、歌单与曲风维度", "游戏库、模拟器中心与局域网联机",
                "媒体库管理、扫描与条目浏览；播放跳转内置播放器", "提交转码任务、按任务 ID 查询进度与取消", "多端续播记录（分页加载）",
                "书架检索与在线阅读", "属性维度（系列/出版社/语言…）可自由增删；上传书籍到书架", "SM-2 间隔重复复习",
                "卡组与卡片维护", "文档检索、预览与阅读", "上传文档到文档库", "账户、会话与服务端信息", "平台审计事件查询（分页加载）",
                "系统通知与回收站提醒（30 秒轮询未读徽标）", "儿童使用时长、内容分级与域许可治理（守护人与管理员）",
                "标记为想读的书；开始阅读 / 标记读完 / 移出清单", "你拥有的与被共享给你的卡组", "块式文档：表格单元格编辑与块批注",
                "已删除的文档与块文档：保留期内可还原，到期彻底删除", "回收站中的照片保留 30 天，到期自动彻底删除",
                "点「阅读」打开详情：表格单元格可编辑，每个块可加批注", "删除的文档/块文档进入回收站（默认保留 30 天）"}) {
            assertFalse(s.contains(gone) || allJs.contains(gone), "第283轮: 解释性文案不得残留: " + gone);
        }
        assertFalse(s.contains("reviewHint") || s.contains("kb-legend"), "第283轮: 复习图例/双态提示不得残留（R4 裁决=删）");
        assertFalse(allJs.contains("放映：空格=暂停"), "第283轮: 放映键盘图例不得残留（键盘功能保留）");
        assertFalse(s.contains("点行填入查询"), "第283轮: 转码任务卡教学性标题后缀已删");
        assertFalse(s.contains("悬停看全量 ID"), "第283轮: 历史表头教学性提示已删（平铺卡片直显全量 ID）");
        // B. chrome 口径延续（第280轮 R1/R2 基线；页头单行化）
        assertTrue(s.contains("class=\"stat-strip head-inline\" id=\"gamesStats\""), "第283轮: 游戏域统计 inline 化延续");
        assertFalse(allJs.contains("backRow.appendChild(backBtn)"), "第283轮: LMS 返回钮独立行不得残留（280 三处+本批两处收编入工具行）");
        // C. 列表平铺覆盖补全（用户口径「所有的列表都应该支持切换平铺」；判定不补者=管理/审计表与已卡片化者，批回报披露）
        assertTrue(ConsoleResources.ASSETS.contains("js/list-flat.js"), "第283轮: js/list-flat.js 须在资产白名单内");
        assertTrue(ConsoleResources.ASSETS.size() >= 40, "ASSETS 白名单 >=40 项（第283轮全页清扫批 40）");
        assertTrue(lfJs.contains("playlists") && lfJs.contains("wants") && lfJs.contains("notif") && lfJs.contains("history"), "第283轮: list-flat 注册表四目标覆盖");
        assertTrue(s.contains("data-listflat=\"playlists\"") && s.contains("data-listflat=\"history\"") && s.contains("data-listflat=\"notif\""), "第283轮: 歌单管理/播放历史/通知列表 [列表|平铺] 切换存在");
        assertTrue(allJs.contains("data-listflat"), "第283轮: 想读清单切换接线存在（domain-books 动态构建）");
        // D. 用户动作静默 catch 清零（R2；代表锚点——全量归类证据与流级探针见批回报/render-harness 第283轮块）
        assertTrue(allJs.contains("if (ok === false) toast(T(\"操作失败\"), false)"), "第283轮: 通知标记已读失败反馈存在");
        assertTrue(allJs.contains("data = null; msg(T(\"parental.loadFailed\"))"), "第283轮: 家长控制在管儿童网络异常反馈存在");
        assertTrue(allJs.split("第283轮·R2", -1).length - 1 >= 8, "第283轮: 用户动作 catch 反馈修复点 >=8（通知1+家长2+游戏4+房间1）");
        // E. 流级探针覆盖（R1：入口 handler→状态→API 桩→失败反馈四环，实跑断言在 render-harness 第283轮块）
        assertTrue(allJs.contains("renderHistory(rows, reset)"), "第283轮: 播放历史渲染入口接平铺分支");
    }

    /** 2026-12-18 第290轮·侧栏折叠批（用户口径「左侧导航栏的相册不能折叠」）：js/photo-sidebar-tree.js 新文件
     *  （侧栏树自 domain-photos.js 786/800 拆块 + 折叠功能）+ ASSETS 41→42 + 外引 + 相册行/组头折叠 chevron +
     *  折叠态持久化 + 展开懒加载 + 折叠态内联建分类自动展开 + i18n 键（zh/en 双块）。 */
    @Test
    void round290SidebarCollapseLanded() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String treeJs = assetText("js/photo-sidebar-tree.js");
        String photosJs = assetText("js/domain-photos.js");
        // 1. 四件套接线：ASSETS 白名单 + 外引（移动函数注册归属 HX.photos 不变→app.js 既有别名零改动；新折叠 API=HX.photoTree）
        assertTrue(ConsoleResources.ASSETS.contains("js/photo-sidebar-tree.js"), "第290轮: js/photo-sidebar-tree.js 须在资产白名单内");
        assertTrue(s.contains("<script src=\"/console/js/photo-sidebar-tree.js\" defer></script>"), "第290轮: js/photo-sidebar-tree.js 须外引");
        assertTrue(ConsoleResources.ASSETS.size() >= 42, "ASSETS 白名单 >=42 项（第290轮侧栏折叠批 42）");
        // 2. 拆块真实性：移动函数定义不得残留 domain-photos.js；注册归属 HX.photos 保留
        assertFalse(photosJs.contains("function renderAlbumSidebar"), "第290轮: renderAlbumSidebar 定义须已移出 domain-photos.js");
        assertFalse(photosJs.contains("function renderCategoryTree"), "第290轮: renderCategoryTree 定义须已移出 domain-photos.js");
        assertFalse(photosJs.contains("function buildCategoryTree"), "第290轮: buildCategoryTree 定义须已移出 domain-photos.js");
        assertFalse(photosJs.contains("function markAlbumActive"), "第290轮: markAlbumActive 定义须已移出 domain-photos.js");
        assertTrue(treeJs.contains("HX.photos"), "第290轮: 移动函数须继续注册 HX.photos（app.js 别名链与 sidebar-create 调用点不变）");
        // 3. 相册级折叠：行首 chevron（原生 button=键盘可达）+ 持久化键 + 展开懒加载（折叠态不拉子树）
        assertTrue(treeJs.contains("data-tree-chev"), "第290轮: 相册行折叠 chevron 存在");
        assertTrue(treeJs.contains("chev.type = \"button\""), "第290轮: 折叠 chevron 须为原生 button（Enter/Space 键盘可达）");
        assertTrue(treeJs.contains("hermitix_photo_collapse_"), "第290轮: 相册级折叠态持久化键存在（view-mode 先例）");
        assertTrue(treeJs.contains("toggleAlbum") && treeJs.contains("expandAlbum") && treeJs.contains("syncAlbumRow"), "第290轮: 相册级折叠切换/强制展开/状态同步入口存在");
        assertTrue(treeJs.contains("if (!collapsed) loadCatSubtree();"), "第290轮: 折叠态不得拉子树（懒加载：展开时才拉，第282轮 loadCatSubtree 链复用）");
        // 4. 组级折叠：组头钮 + 只藏相册列表（侧栏框架不动）+ 持久化 + chevron 态
        assertTrue(s.contains("id=\"albumGroupCollapse\""), "第290轮: 相册组头折叠钮须存在");
        assertTrue(treeJs.contains("hermitix_photo_group"), "第290轮: 组级折叠态持久化键存在");
        assertTrue(treeJs.contains("toggleGroup") && treeJs.contains("syncGroup"), "第290轮: 组级折叠切换/同步存在");
        assertTrue(photosJs.contains("hermitix_photo_side"), "第290轮: photoSideHidden 整体隐藏侧栏语义保留（组级只藏列表·两者语义区分）");
        // 5. 折叠态视觉：chevron 旋转规则（collapsed 类→transform）
        assertTrue(s.contains(".cat-chev.collapsed"), "第290轮: chevron 折叠态旋转 CSS 规则存在");
        // 6. i18n 键（zh/en 双块同加，R4 无解释文案——aria-label/title 语义自明）
        String i18n = assetText("i18n.js");
        for (String k : new String[] {"收起相册分类", "展开相册分类", "收起相册列表", "展开相册列表"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }

    /** 2026-12-18 第292轮·相册管理枢纽+存储类型化批（用户裁决「重构为存储绑定+相册运维枢纽」+「新增 LOCAL 类型」）：
     *  管理页=绑定表（相册名|绑定|照片数|创建时间|运维；内联改绑）+ 创建表单移出管理页（收敛侧栏内联——三元素保留为隐藏桥接，
     *  sidebar-create 第291轮桥接契约零影响）+ 改名 PUT 全量替换语义（缺失字段=清除→随 name 同送当前绑定）
     *  + settings 存储卡类型化（type 单选条件字段 + 列表类型列；type 缺失回落 S3）+ i18n 键（zh/en 双块）。 */
    @Test
    void round292AlbumManageHubAndStorageTyping() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        String allJs = allConsoleJs();
        String i18n = assetText("i18n.js");
        // 1. 相册管理表：五列（相册|绑定|照片数|创建时间|操作）+ tbody 渲染容器
        assertTrue(s.contains("id=\"albumManageTable\"") && s.contains("id=\"albumManageBody\""), "第292轮: 相册管理表（tbody=albumManageBody）");
        assertTrue(s.contains("<th data-i18n=\"绑定\">绑定</th>") && s.contains("<th data-i18n=\"照片数\">照片数</th>") && s.contains("<th data-i18n=\"创建时间\">创建时间</th>"), "第292轮: 表头列齐备（相册|绑定|照片数|创建时间|操作）");
        // 2. 创建表单移出管理页（用户裁决）：可见创建表单移除；三元素保留为侧栏编辑器隐藏桥接（契约零影响）
        assertTrue(s.contains("id=\"albumCreateBridge\" class=\"hide\""), "第292轮: 创建表单移出管理页（收敛侧栏内联；#albumCreateBridge 隐藏桥接）");
        assertTrue(s.contains("id=\"albumName\"") && s.contains("id=\"albumStorage\"") && s.contains("id=\"albumPrefix\""), "第292轮: 桥接三元素保留（createAlbum/sidebar-create 第291轮桥接契约不变）");
        // 3. 运维枢纽：绑定表渲染+内联改绑行+改名 PUT 全量语义（主会话警示·storage-local-be 披露6）
        assertTrue(allJs.contains("function renderAlbumManageTable(") && allJs.contains("function buildAlbumRebindRow("), "第292轮: 绑定表渲染+内联改绑行构造存在");
        assertTrue(allJs.contains("hit.storageProfileId != null ? hit.storageProfileId : null"), "第292轮: 改名 PUT 全量语义（当前绑定随 name 同送——改名不清绑定）");
        assertTrue(allJs.contains("改绑未生效（服务端未更新存储绑定）"), "第292轮: 改绑未生效披露 toast 存在（禁静默；后端未部署期回落）");
        // 4. settings 存储卡类型化：类型单选+条件字段+列表类型列+类型回落（type 缺失→S3）
        assertTrue(s.contains("id=\"spTypeLocal\"") && s.contains("id=\"spTypeS3\"") && s.contains("id=\"spLocalPath\""), "第292轮: 存储表单类型单选（本地目录|对象存储）+本地目录路径字段");
        assertTrue(s.contains("<th data-i18n=\"类型\">类型</th>"), "第292轮: 存储列表类型列");
        assertTrue(allJs.contains("function syncStorageTypeUI(") && allJs.contains("function spTypeOf("), "第292轮: 条件字段同步+类型回落（type 缺失→S3·后端未部署期）");
        assertTrue(allJs.contains("T(\"名称/本地目录必填\")"), "第292轮: LOCAL 保存校验（名称/本地目录必填）");
        // 5. i18n 键（zh/en 双块同加，photos-ux 批先例）
        for (String k : new String[] {"绑定", "默认继承", "本地", "对象", "照片数", "改绑", "已改绑", "配置不可读", "本地目录", "存储配置", "名称/本地目录必填"}) {
            assertTrue(i18n.contains("\"" + k + "\""), "i18n 词典含键: " + k);
        }
    }
}
