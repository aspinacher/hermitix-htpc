package com.bb_docs.hermitix.console;

import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.*;

/** CP-10 验收前置：SPA 资源在 jar/classpath 内完整可达；白名单脚本资产可直出。 */
class ConsoleResourcesTest {

    @Test
    void indexIsCompleteHtml() {
        byte[] html = ConsoleResources.index();
        assertNotNull(html, "web/index.html 应在 classpath 内");
        String s = new String(html, StandardCharsets.UTF_8);
        String appJs = new String(ConsoleResources.asset("app.js"), StandardCharsets.UTF_8);
        String i18n = new String(ConsoleResources.asset("i18n.js"), StandardCharsets.UTF_8);
        assertTrue(s.contains("Hermitix 控制台"), "标题存在");
        assertTrue(appJs.contains("api/auth/login"), "登录调用存在（FP-C101，主脚本外置后查 app.js）");
        assertTrue(appJs.contains("/health"), "健康拉取存在（FP-C102，主脚本外置后查 app.js）");
        assertTrue(appJs.contains("/api/audit/events"), "审计查询存在（主脚本外置后查 app.js）");
        assertTrue(appJs.contains("api/libraries"), "视频库管理存在（Q-P53 网页版方向，主脚本外置后查 app.js）");
        assertTrue(appJs.contains("api/media/upload"), "视频上传入口存在（网页版方向）");
        assertTrue(appJs.contains("api/transcode"), "转码管理存在（网页版方向）");
        assertTrue(appJs.contains("loadMyTranscodeTasks"), "转码任务列表存在（不再只按 ID 手动查）");
        assertTrue(appJs.contains("m.titleRaw"), "条目标题须用模型字段 titleRaw（MediaItem 无 title，禁猜字段名）");
        assertTrue(appJs.contains("makePager("), "统一分页助手存在（usability-audit 分页族五视图同款修复）");
        assertTrue(appJs.contains("auditPager") && appJs.contains("photoPager") && appJs.contains("musicPager")
            && appJs.contains("shelfPager") && appJs.contains("historyPager"),
            "五分页器实例齐备（审计/照片/音乐/书架/播放历史——原五视图硬编码 limit 无翻页）");
        assertTrue(appJs.contains("body.data && body.data.items"), "docs 列表按实测形状 {code,data:{items}} 解析");
        assertTrue(appJs.contains("(b.format || \"-\").toUpperCase()"), "books format 同标准防崩（models 不保证非空）");
        assertTrue(s.contains("shelfZero"), "Carbon 空态两分：书籍有「过滤零结果」态（区分初始空）");
        assertTrue(s.contains("videoItemZero"), "Carbon 空态两分：视频条目有「过滤零结果」态（区分初始空）");
        assertTrue(appJs.contains("function failMsg"), "错误态统一呈现存在（Cloudscape 三态规范的错误态）");
        assertTrue(appJs.contains("function esc(s)"), "XSS 防护 esc() 助手存在（用户可控字段进 innerHTML 前转义）");
        assertTrue(s.contains("aria-label=\"用户名\""), "关键输入有 aria-label（G4 placeholder 不当标签）");
        assertTrue(appJs.contains("tabIndex = 0"), "任务行键盘可及性（T3 tabindex+role+Enter/Space）");
        assertTrue(appJs.contains("aria-live"), "toast 容器 aria-live（G3 读屏播报）");
        assertTrue(appJs.contains("esc(b.title || b.id"), "books 用户可控字段（书名/作者）esc 转义");
        assertTrue(appJs.contains("esc(ev.detailJson"), "审计用户可控字段（detailJson）esc 转义");
        assertTrue(appJs.split("\\QfailMsg(\\E").length - 1 >= 6, "≥6 视图失败分支接入重试按钮（Cloudscape 错误态规范）");
        assertTrue(appJs.contains("api/playback/history"), "播放历史存在（网页版方向）");
        assertTrue(appJs.contains("videoPageInfo"), "视频条目分页信息存在（库大时不丢条目）");
        assertTrue(appJs.contains("videoPage = 1"), "切库/扫描/建库/上传后应重置到第 1 页");
        assertTrue(s.contains("view-video"), "视频视图存在（Q-P53 网页版方向）");
        // 第 156 轮 IA 重构（用户反馈：域切换按钮化 + 左 logo 回首页 + 右头像登录登出）。
        assertTrue(s.contains("class=\"topbar\""), "顶栏骨架（IA 重构）");
        // 第 162 轮 IA（用户反馈：域应由「一个按钮」切换而非一排按钮；右上角头像按钮点开菜单）。
        assertTrue(s.contains("id=\"domainBtn\""), "单按钮域选择器存在");
        assertTrue(s.contains("id=\"domainMenu\""), "域下拉菜单容器存在");
        assertTrue(s.contains("id=\"userBtn\""), "用户头像按钮存在");
        assertTrue(s.contains("id=\"userMenu\""), "用户菜单容器存在（登录/登出）");
        assertTrue(appJs.contains("DOMAIN_LABEL"), "域标签表存在（单按钮当前域回显）");
        assertTrue(appJs.contains("domain-pick"), "域选择委托存在");
        assertTrue(appJs.contains("user-menu"), "用户菜单委托存在");
        // 第 163 轮 IA（用户反馈：域切换只有域；转码/播放历史归视频域子页；审计移用户菜单）。
        assertTrue(s.contains("id=\"videoSubnav\""), "视频域子导航存在（媒体库/转码/播放历史）");
        assertTrue(s.contains("id=\"view-settings\""), "设置视图存在（头像菜单入口）");
        assertTrue(s.contains("id=\"view-about\""), "帮助与关于视图存在");
        assertTrue(appJs.contains("VIDEO_SUBS"), "视频子页表存在");
        assertTrue(appJs.contains("vsub"), "视频子导航委托存在");
        assertTrue(appJs.contains("user-nav"), "用户菜单导航委托存在（设置/关于/审计）");
        // 第 164 轮 IA 四批（用户：管理功能不放域首页）：图片域拆浏览/管理 + 分类 CRUD。
        assertTrue(s.contains("id=\"photoSubnav\""), "图片域浏览/管理子导航存在");
        assertTrue(s.contains("id=\"photoManage\""), "图片管理面板存在（管理功能沉降处）");
        assertTrue(appJs.contains("loadCategoryManage"), "分类管理函数存在（CRUD）");
        assertTrue(appJs.contains("psub"), "图片子导航委托存在");
        // 第 165 轮 IA 四批推广：音乐域拆浏览/管理（扫描沉降，播放器与浏览留首页）。
        assertTrue(s.contains("id=\"musicSubnav\""), "音乐域浏览/管理子导航存在");
        assertTrue(s.contains("id=\"musicBrowse\""), "音乐浏览面板存在");
        assertTrue(appJs.contains("markMusicSub"), "音乐子导航函数存在");
        // 第 166 轮 IA 四批推广：书籍域拆浏览/管理（上传沉降，书架留首页）。
        assertTrue(s.contains("id=\"booksSubnav\""), "书籍域浏览/管理子导航存在");
        assertTrue(appJs.contains("markBooksSub"), "书籍子导航函数存在");
        // 第 168 轮 IA 四批推广：文档域拆浏览/管理（上传沉降，文档库留首页）。
        assertTrue(s.contains("id=\"docsSubnav\""), "文档域浏览/管理子导航存在");
        assertTrue(appJs.contains("markDocsSub"), "文档子导航函数存在");
        // 第 169 轮 IA 四批收尾：学习域拆复习/管理（复习流留首页，卡组管理沉降）——六域全部落地。
        assertTrue(s.contains("id=\"learnSubnav\""), "学习域复习/管理子导航存在");
        assertTrue(appJs.contains("markLearnSub"), "学习子导航函数存在");
        // 第 172 轮 视觉打磨：六域 hero 统计条（health 主计数 + 各域真实端点副计数）。
        // 第259轮：图片域统计条已从 page-head 移到底部状态栏（photoStatusBar），
        // 断言跟随设计（旧 id=photoStats 已不存在；app.js 侧 renderDomainStats 调用点同步迁移）。
        assertTrue(s.contains("id=\"photoStatusBar\""), "图片域统计移到底部状态栏");
        assertTrue(s.contains("id=\"photoSelToggle\""), "图片批量选择入口存在");
        assertTrue(s.contains("id=\"learnStats\""), "学习域统计条存在");
        assertTrue(appJs.contains("DOMAIN_STATS"), "域统计规格表存在（键名 live 核验）");
        assertTrue(appJs.contains("renderDomainStats"), "域统计渲染函数存在");
        // 第 173 轮 视觉打磨：音乐三栏布局 + 书架进度条（替代纯文本）。
        // 第227轮：音乐浏览页已从 music-cols 迁移到统一的 photo-cols 两栏侧栏（artistTree 入 cat-tree-side）。
        assertTrue(s.contains("id=\"artistTree\" class=\"cat-tree cat-tree-side\""), "音乐浏览页艺术家树在统一侧栏内（第227轮迁移）");
        assertTrue(appJs.contains("progressBar"), "进度条函数存在（书籍进度可视化）");
        // 第 177 轮 体验细化：图片灯箱（原图优先+左右翻页+键盘导航+位置提示）。
        assertTrue(s.contains("id=\"lbNav\""), "灯箱导航条存在");
        assertTrue(appJs.contains("lbGo"), "灯箱翻页函数存在（循环取模）");
        assertTrue(appJs.contains("ArrowLeft"), "灯箱键盘导航存在（左右键）");
        assertTrue(appJs.contains("/original"), "原图端点优先存在（thumb 兜底）");
        // 第 178 轮 体验细化：epub 字号/翻页控件 + 音乐连播队列。
        assertTrue(s.contains("id=\"epubCtl\""), "epub 阅读控件存在（翻页/字号）");
        assertTrue(appJs.contains("epubFontStep"), "epub 字号调节函数存在（80~220 夹取）");
        assertTrue(appJs.contains("musicQueueNext"), "音乐连播函数存在（ended 自动下一首）");
        // 第 179 轮 体验细化：播放器手动切歌 + 转码进度轮询。
        assertTrue(s.contains("data-act=\"music-prev\""), "播放器上一首按钮存在");
        assertTrue(appJs.contains("function musicQueuePrev"), "上一首函数本体存在（防引用悬空）");
        assertTrue(appJs.contains("tcPollTimer"), "转码轮询定时器存在（活动任务自刷）");
        assertTrue(appJs.contains("tcLastState"), "转码终态跃迁跟踪存在（完成 toast）");
        assertTrue(s.contains("class=\"rv-card\""), "学习复习卡放大化存在（Anki 式大卡面）");
        assertTrue(s.contains("rv-front") && s.contains("rv-back"), "复习卡正背面分区存在");
        assertTrue(s.contains("id=\"settingsPluginTable\""), "设置页插件清单表存在（真实 /health 数据，避开首页同名表）");
        // 第 189 轮：书籍多级分类管理面板 + 浏览页分类树筛选 + 书架挂分类。
        assertTrue(s.contains("id=\"bookCatTable\""), "书籍分类管理表存在");
        assertTrue(s.contains("id=\"bookCatTree\""), "书籍浏览页分类树筛选存在");
        assertTrue(appJs.contains("loadBookCatManage"), "书籍分类管理渲染函数存在");
        assertTrue(appJs.contains("bcat-pick"), "书籍分类树筛选委托存在");
        // 第 191 轮：视频海报格接 V9 poster 端点（失败静默保占位，禁假图）。
        assertTrue(appJs.contains("/poster"), "视频海报格请求 poster 端点存在");
        assertTrue(appJs.contains("URL.createObjectURL(b2)"), "海报格 blob 加载（流式字节，禁回退预签名直链）");
        // 第 192 轮：设置页对象存储端点只读展示（media /api/health；禁假数据）。
        assertTrue(appJs.contains("storage-row") || appJs.contains("对象存储端点"), "设置页存储端点只读行存在");
        // 第 196 轮：首页内容概览磁贴（六域实时计数+点击进域；消费优先 IA）。
        assertTrue(s.contains("id=\"domainTiles\""), "首页六域磁贴容器存在");
        assertTrue(appJs.contains("renderDomainTiles"), "磁贴渲染函数存在（真实计数禁假数字）");
        assertTrue(appJs.contains("renderDomainTiles();"), "refresh 挂磁贴渲染存在");
        // 第 203 轮：metricValue 必须按 /health 信封 data.checks 读 metrics（原裸 h.checks 恒空 → 磁贴全显 -）。
        assertTrue(appJs.contains("(h.data && h.data.checks) || h.checks"), "磁贴/域统计按信封 data.checks 读 metrics（203 轮磁贴计数修复）");
        assertFalse(appJs.contains("HEALTH_CACHE = {}"), "health 拉取失败不得落永久空缓存（恢复后仍显 - 的缺陷形态不得复活）");
        // 第 197 轮：转码任务五态徽章。
        assertTrue(appJs.contains("function statusBadge"), "转码状态徽章函数存在（五态）");
        assertTrue(appJs.contains("td3.appendChild(statusBadge(tk.status))"), "任务表状态列接徽章存在");
        assertTrue(s.contains("st-badge"), "徽章 CSS 存在（run/queue/ok/fail/cancel 五态色）");
        // 第 198 轮：Anki 式复习快捷键（空格显示答案/1-4 评分）+ 可见图例。
        assertTrue(s.contains("kb-legend"), "复习快捷键图例存在（空格/1-4 可见提示）");
        assertTrue(appJs.contains("空格=显示答案") || appJs.contains("e.key === \" \""), "空格快捷键分支存在");
        assertTrue(appJs.contains("空格显示背面"), "提示文案含快捷键引导存在");
        // 第 199 轮：播放历史迷你进度条（position/duration 真实百分比）。
        assertTrue(appJs.contains("function historyProgress"), "历史进度条函数存在");
        assertTrue(appJs.contains("td2.appendChild(historyProgress(r.positionSeconds, r.durationSeconds))"), "历史已播位置列接进度条存在");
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
        assertTrue(appJs.contains("loadAlbumStorageOptions"), "第233轮：存储选项加载函数存在");
        assertTrue(appJs.contains("body.storageProfileId"), "第233轮：创建相册传存储绑定参数");
        // 第234轮·批H：视频库/学习卡组同款
        assertTrue(s.contains("id=\"libStorage\""), "第234轮：新建媒体库表单含存储下拉");
        assertTrue(s.contains("id=\"deckStorage\""), "第234轮：新建卡组表单含存储下拉");
        assertTrue(appJs.contains("fillStorageSelect"), "第234轮：通用存储选项填充函数存在");
        assertTrue(appJs.contains("payload.storage_profile_id"), "第234轮：建媒体库传存储参数");
        // 第235轮·批H：歌单/书籍分类/文档标签同款
        assertTrue(s.contains("id=\"playlistStorage\""), "第235轮：新建歌单表单含存储下拉");
        assertTrue(s.contains("id=\"catStorage\""), "第235轮：新建书籍分类表单含存储下拉");
        assertTrue(s.contains("id=\"tagStorage\""), "第235轮：新建文档标签表单含存储下拉");
        assertTrue(appJs.contains("function createPlaylist"), "第235轮：歌单创建函数（补 UI 缺口）");
        assertTrue(appJs.contains("loadPlaylistManage"), "第235轮：歌单管理列表渲染存在");
        // 第236轮：侧栏两级树（相册/分类并列 + 分组标题），消灭「分类属于谁」
        assertTrue(s.contains("id=\"albumTreeBody\""), "第236轮：相册渲染进侧栏（albumTreeBody）");
        assertTrue(s.contains("id=\"albumGroupTitle\"") && s.contains("data-i18n=\"相册\""), "第249轮：侧栏改为一棵树，相册为一级标题（原「相册·精选集合/分类·归属地」两组并列已废）");
        assertTrue(appJs.contains("listByAlbum") || appJs.contains("albums/\" + a.id + \"/categories"), "第249轮：相册内分类经相册作用域端点加载（V10 album_id）");
        assertTrue(appJs.contains("function pickAlbum"), "第236轮：侧栏点相册筛选函数存在");
        // 第236轮增补（判读反馈修复）：三条标题→一条、双高亮、空态占格
        assertTrue(s.contains("side-group-title-main"), "第236轮：侧栏头部合并为单一标题（消除三条标题并存）");
        assertTrue(s.contains("photo-stage"), "第236轮：照片空态覆盖层（不再占网格格与照片并列）");
        assertTrue(appJs.contains("cat-new-under") && appJs.contains("cat-rename") && appJs.contains("cat-delete"),
            "第249轮：创建分类按钮在相册行（cat-new-under），且分类支持改名/删除（用户反馈）");
        assertTrue(s.contains("side-rel-hint"), "第249轮：侧栏有相册/分类关系说明");
        assertTrue(appJs.contains("id !== \"\" && id === cur"), "第236轮：相册根节点不参与高亮（双高亮修复）");
        // 第237轮：两级树推广五域（head 语义化 + learn 卡组侧栏）
        assertTrue(s.contains("音乐库 · 曲目浏览"), "第237轮：音乐侧栏标题语义化");
        assertTrue(s.contains("媒体库 · 空间"), "第237轮：视频侧栏标题语义化");
        assertTrue(s.contains("分类 · 归属地"), "第237轮：书籍侧栏标题语义化");
        assertTrue(s.contains("标签 · 归类"), "第237轮：文档侧栏标题语义化");
        assertTrue(s.contains("卡组 · 学习空间"), "第237轮：学习域新增卡组侧栏");
        assertTrue(appJs.contains("function renderDeckSidebar"), "第237轮：卡组侧栏渲染函数");
        // 第238轮·§3 相册密码前端
        assertTrue(s.contains("id=\"albumPwModal\""), "第238轮：相册密码/解锁对话框存在");
        assertTrue(s.contains("id=\"albumPwInput\""), "第238轮：口令输入框为 password 类型");
        assertTrue(appJs.contains("function openAlbumPw"), "第238轮：解锁/设密弹窗函数");
        assertTrue(appJs.contains("function submitAlbumPw"), "第238轮：口令提交（解锁/设密/取消）");
        assertTrue(appJs.contains("function readAlbumPhotos"), "第238轮：读相册的 423→弹解锁流程");
        assertTrue(appJs.contains("X-Space-Unlock"), "第238轮：解锁令牌经请求头发送（第246轮统一为 X-Space-Unlock，六域同名）");
        assertTrue(appJs.contains("hermitix_album_tokens"), "第238轮：令牌本地存储（不含明文口令）");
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
        assertTrue(appJs.contains("function mediaTypeLabel"), "第242轮：媒体库类型本地化（movie/tv → 电影/剧集）");
        assertTrue(appJs.contains("function T(k)"), "第242轮：JS 侧取文案助手存在");
        // 第241轮·§5 布局重设计
        assertTrue(s.contains("calc(100dvh - 56px)"), "第241轮：内容区吃满视口（min-height: calc(100dvh - 56px)）");
        assertTrue(s.contains("align-items: stretch !important"), "第241轮：两栏同高（撤掉 align-items:start）");
        assertTrue(s.contains("max-height: none !important"), "第241轮：表格/侧栏树撤掉矮钳制（60vh/520px）");
        assertTrue(s.contains(".photo-stage > .empty"), "第241轮：空态在弹性链内填满居中");
        assertTrue(appJs.contains("function pickDeck"), "第237轮：点卡组筛选复习队列");
        assertTrue(s.contains("#albumTreeBody .cat-root.active { color: var(--color-ink2) !important;"),
                "第236轮：相册组根节点 CSS 永久禁高亮（双保险，杜绝双高亮）");
        // 第 185 轮：docs 多级标签管理面板 + 浏览页标签树筛选。
        assertTrue(s.contains("id=\"docTagTable\""), "docs 多级标签管理表存在");
        assertTrue(s.contains("id=\"docTagTree\""), "docs 浏览页标签树筛选存在");
        assertTrue(appJs.contains("loadDocTagManage"), "docs 标签管理渲染函数存在");
        assertTrue(appJs.contains("doc-tag-pick"), "标签树筛选委托存在");
        assertTrue(appJs.contains("localeCompare"), "插件清单排序渲染存在");
        assertTrue(appJs.contains("className = \"prof\""), "转码档位徽章存在");
        assertTrue(appJs.contains("SUCCEEDED"), "转码终态判定存在（成功/失败/取消）");
        assertTrue(appJs.contains("addEventListener"), "连播 ended 监听挂载存在");
        assertTrue(appJs.contains("cell.appendChild(progressBar(pc))"), "书架进度单元格接入进度条");
        // 第 174 轮 视觉打磨：照片日期分组头 + 学习统计迷你条。
        assertTrue(appJs.contains("month-head"), "照片按月轻分组头存在（重设计后时间线形式）");
        assertTrue(appJs.contains("mini-bar"), "学习统计迷你条存在");
        assertTrue(appJs.contains("grid._seenMonth"), "月分组 seen 兜底存在（分页追加重见过期不重复出头）");
        // 第 175 轮 视觉打磨：视频条目海报列 + 首页业务卡图标。
        assertTrue(s.contains("class=\"vpost\"") || appJs.contains("vpost"), "视频海报列存在（占位禁假图）");
        assertTrue(s.contains("class=\"ico\""), "首页业务卡图标存在");
        assertTrue(s.contains("<th data-i18n=\"海报\">海报</th>"), "视频条目表头含海报列（第243轮 i18n 后带 data-i18n）");
        // 第 167 轮 IA 四批推广：视频域加「管理」tab（新建库/媒体库表/上传沉降），条目留浏览。
        assertTrue(s.contains("id=\"videoManage\""), "视频管理面板存在（新建库/上传沉降）");
        assertTrue(s.contains("id=\"videoItems\""), "视频条目浏览面板存在");
        assertTrue(appJs.contains("renderSettings"), "设置渲染函数存在（真实信息，禁假控件）");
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
        assertTrue(appJs.contains("const VIEWS = ["), "app.js 应含 const VIEWS = [...] 路由表（第249轮加固）");
        for (String need : new String[] {"login","home","photos","video","music","books","learn","docs","settings","about","audit","reader"}) {
            assertTrue(viewIds.contains(need), "HTML 必须有 id=view-" + need + " 的 section（缺=该视图全白）");
        }

        for (String v : viewIds) {
            assertTrue(appJs.contains("\"" + v + "\""), "VIEWS 路由表必须含 " + v + "（漏项=该视图进入后内容区全空）");
        }
        assertTrue(appJs.contains("\"login\"" + ", " + "\"home\"" + ", " + "\"video\""), "VIEWS 路由表必须含 video（缺 dereg 会导致视图永不显示）");
        // 会话保持锚点随 CSP 外置迁移：index.html 已无内联脚本，载体在 app.js（下方双键断言）。
        assertTrue(
            appJs.contains("hermitix_token") && appJs.contains("hermitix.token"),
            "双页共享会话：两键读写并存（Q-P53 网页版方向）"
        );
        assertTrue(appJs.contains("/api/auth/refresh"), "token 刷新调用存在（30 分钟过期自动续期）");
        assertTrue(appJs.contains("hermitix_refresh"), "refresh 落盘存在（轮换后更新）");
        assertTrue(appJs.contains("pollTranscodeTask"), "转码进度自动轮询存在");
        assertTrue(appJs.contains("\"done\""), "终态集合须含 done（源码 TranscodeTask.DONE，禁猜 completed）");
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
        // L2: token 过期重登引导（第 95 轮高危）
        assertTrue(appJs.contains("expireSession"), "refresh 失败须清会话并回登录页（L2）");
        assertTrue(appJs.contains("登录已过期，请重新登录"), "过期提示文案须明确（L2）");
        // L1: 全站 Enter 提交（第 95 轮高危）
        assertTrue(appJs.contains("e.key !== \"Enter\""), "Enter 键提交映射表存在（L1，主脚本外置后查 app.js）");
        // P1 族: historyMsg 元素与 failMsg null 护栏（第 95 轮高危 + 漏网防护）
        assertTrue(s.contains("id=\"historyMsg\""), "P1: historyMsg 元素必须在（整视图 TypeError 根因）");
        assertTrue(appJs.contains("if (!el) return;"), "failMsg 空值护栏存在（P1 同款族防崩）");
        // LE1: 删除成功反馈须校验 resp.ok（第 95 轮高危；主脚本外置后查 app.js）
        assertTrue(appJs.contains("if (resp.ok) { toast(T(\"卡组已删除：\""),
                "删除卡组禁假成功（LE1）；第243轮 i18n 后原文包 T()");
        // BK1/DC1/loadAlbums: 加载失败禁静默（第 95 + 129 轮，129 轮抓出漏网）
        assertTrue(appJs.contains("T(\"书架加载失败") || appJs.contains("书架加载失败"), "书架加载失败可见可重试（BK1）");
        assertTrue(appJs.contains("T(\"文档库加载失败") || appJs.contains("文档库加载失败"), "文档库加载失败可见可重试（DC1）");
        assertTrue(appJs.contains("T(\"相册加载失败，请重试\"") || appJs.contains("相册加载失败，请重试"), "相册加载失败禁伪装空态（129 轮漏网修复）");
        // LE6: 卡组统计列（第 122 轮，推翻契约限制误判；th 在 HTML、c-count 列类在 app.js）
        assertTrue(s.contains("<th data-i18n=\"卡片数\">卡片数</th>"), "卡组统计列表头存在（LE6；i18n 后带 data-i18n）");
        assertTrue(appJs.contains("class='c-count'"), "卡片数列渲染存在（LE6）");
        assertTrue(appJs.contains("dueByDeck"), "待复习按 deckId 分组计算（LE6）");
        // BK3: PDF 禁猜页 + 明示（第 122 轮）
        assertTrue(appJs.contains("PDF 页码跟踪待支持"), "PDF 拿不到真实页码须明示（BK3，主脚本外置后查 app.js）");
        assertTrue(appJs.contains("reportProgress(String(pct), pct)"), "修复 percent 参数错位（BK3 旁支 bug，主脚本外置后查 app.js）");
        // P3/P5: 播放历史渲染完整性（第 135 轮修：多行 edit 曾吞掉 pos 定义致 ReferenceError，
        // node --check 只查语法、冒烟不执行渲染，两道验证都抓不到 → 针对性断言防复发）。
        assertTrue(appJs.contains("const pos = r.positionSeconds"), "播放历史位置列变量必须在（曾因多行 edit 丢失）");
        assertTrue(appJs.contains("const dur = r.durationSeconds"), "播放历史时长列变量必须在");
        // P5: 相对时间助手（第 119 轮）
        assertTrue(appJs.contains("function relTime"), "相对时间助手存在（P5）");
        // G5: 模态焦点管理（第 119 轮）
        assertTrue(appJs.contains("modalLastFocus") && appJs.contains("modalFocusables"), "模态焦点三件套存在（G5）");
        // G3: toast 读屏播报（第 113 轮）
        assertTrue(s.contains("aria-live=\"polite\""), "toast aria-live 播报（G3）");
        // LE3: 评分双态提示（第 114 轮）
        assertTrue(appJs.contains("空格=正确") && appJs.contains("空格显示背面"), "评分按钮双态提示（LE3，第 198 轮含快捷键引导）");
        // T5: 转码进度条（第 114 轮）
        assertTrue(appJs.contains("overflow:hidden"), "转码进度条容器存在（T5）");
        // V2: 上传进度 XHR（第 114 轮）
        assertTrue(appJs.contains("new XMLHttpRequest"), "上传进度走 XHR（V2）");
        assertTrue(appJs.contains("upload.onprogress"), "单文件上传百分比（V2）");
        // 图片域重设计：上传按钮在照片网格之前的上下文头（先进分类再上传）。
        int photoUploadBtn = s.indexOf("id=\"photoUploadBtn\"");
        int photoGrid = s.indexOf("id=\"photoGrid\"");
        assertTrue(photoUploadBtn > 0 && photoGrid > 0 && photoUploadBtn < photoGrid, "上传按钮须在照片网格之前（上下文头）");
        assertTrue(s.contains("id=\"catNewForm\"") && s.contains("cat-create-quick"), "分类就地新建入口存在（左侧栏）");
        assertTrue(s.contains("layout-toggle") && s.contains("data-act=\"photo-layout\""), "布局切换（网格/列表）存在");
        assertTrue(appJs.contains("hermitix_photo_layout"), "布局选择落盘记忆存在");
        assertTrue(appJs.contains("&categoryId="), "上传请求携带 categoryId（上传即落分类）");
        assertTrue(appJs.contains("photoCtxName"), "分类上下文名同步存在（syncPhotoCtx）");
        assertFalse(appJs.contains("albumSel"), "旧相册选择器已从浏览页移除");
        // 第 206 轮：上传断线根修——change 监听必须路由 photo-upload/video-upload（文件选择才触发 upload 函数）。
        assertTrue(appJs.split("name === \"photo-upload\"").length - 1 >= 2, "change 监听必须与 click 同样路由 photo-upload（上传断线回归守卫）");
        assertTrue(appJs.contains("请先在左侧选择一个分类"), "未选分类点上传必须有 toast 反馈（禁静默）");
        assertFalse(s.contains("id=\"photoUploadBtn\" disabled"), "上传按钮禁用态不得复活（禁用按钮连点击事件都不派发=零反馈）");
        assertTrue(s.contains("photo-side-toggle") && appJs.contains("hermitix_photo_side"), "左侧分类栏收起/展开开关存在且记忆");
        // 第 207 轮：缩略图服务端字节流 + blob 加载（预签名直链指向存储内网地址，浏览器不可达，禁复活）。
        assertTrue(appJs.contains("createObjectURL"), "缩略图/查看器走 blob 加载（禁回退预签名直链）");
        assertTrue(s.contains("id=\"albumFilter\"") && appJs.contains("albumId="), "浏览页相册筛选存在（相册成为真实浏览维度）");
        assertTrue(s.contains("videoTranscode") && s.contains("videoHistory"), "转码/播放历史收编为视频域内 tab（修切换无法切回）");
        assertTrue(s.contains("musicPlayerBar") && appJs.contains("musicPlayerBar"), "音乐播放条改为底部紧凑条（禁大长条占中）");
        assertTrue(s.contains("albumManageList") && s.contains("catManageTree") && appJs.contains("viewAlbum"), "管理页相册卡（计数/查看/改名/删除）与分类树就地操作");
        assertTrue(s.contains("musicFacetSel") && s.contains("musicFacetManage") && appJs.contains("loadMusicFacets"), "音乐属性维度：浏览页 facet 筛选 + 管理页配置卡（Phase 2）");
        assertTrue(s.contains("videoFacetSel") && s.contains("videoFacetManage") && appJs.contains("loadVideoFacets"), "视频属性维度：浏览页 facet 筛选 + 管理页配置卡（Phase 2）");
        assertTrue(s.contains("bookFacetSel") && s.contains("bookFacetManage") && appJs.contains("loadBookFacets"), "书籍属性维度：浏览页 facet 筛选 + 管理页配置卡（Phase 2）");
        assertTrue(appJs.split("\\QopenTaxPanel(\\E").length - 1 >= 4, "属性打标面板存在且接入音乐/视频/书籍三域（Phase 2 打标入口）");
        // V7 多级分类树（第 158 轮·IA 要求「各域多级分类」第一域前端）：分类筛选由平面 select 改树面板。
        assertTrue(s.contains("id=\"catTree\""), "分类树容器存在（多级分类筛选）");
        assertTrue(appJs.contains("buildCategoryTree"), "前端建树函数存在（孤儿挂 roots 禁丢）");
        assertTrue(appJs.contains("cat-pick"), "分类树节点点击委托存在");
        assertFalse(s.contains("id=\"catSel\""), "旧平面分类 select 已移除");
        // 第 159 轮·音乐三级树（IA 各域多级分类）：artist-album-track 天然三级前端化。
        assertTrue(s.contains("id=\"artistTree\""), "艺术家树容器存在（音乐三级浏览）");
        assertTrue(appJs.contains("loadArtists"), "艺术家树加载函数存在");
        assertTrue(appJs.contains("album-scope"), "专辑精确 scope 委托存在");
        assertTrue(appJs.contains("music-scope-all"), "返回全部曲目委托存在");
        // T4b: 轮询可见指示（第 118 轮）
        assertTrue(s.contains("tcPollIndicator"), "转码轮询可见指示（T4b）");
        // H5: 指标 chip 口径（第 116 轮）
        assertTrue(appJs.contains("health 探针 metrics"), "指标 chip 统计口径 title（H5）");
        // M3: 播放行高亮（第 118 轮）
        assertTrue(s.contains("tr.playing"), "音乐播放行高亮（M3）");
        // 空态两分五视图（第 111/118 轮 T4 关闭）
        for (String zero : new String[]{"photoZero", "musicZero", "shelfZero", "docsZero", "videoItemZero"}) {
            assertTrue(s.contains("id=\"" + zero + "\""), "零结果态必须在: " + zero);
        }
        // 分页族五视图接线（第 114 轮）
        for (String pager : new String[]{"photoPager", "musicPager", "shelfPager", "historyPager", "auditPager"}) {
            assertTrue(appJs.contains(pager + " = makePager"), "分页器实例必须在: " + pager);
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
        assertFalse(s.contains("<script>"), "不得残留内联 <script>（CSP 阻断=页面死壳）");
        assertFalse(java.util.regex.Pattern.compile("on(click|change)=\"").matcher(s).find(), "不得残留内联事件属性 onclick/onchange（CSP 阻断）");
        String appJs = new String(ConsoleResources.asset("app.js"), StandardCharsets.UTF_8);
        assertTrue(appJs.contains("bindActions"), "app.js 必须含静态事件委托绑定器");
        assertFalse(appJs.contains("(0, eval)"), "app.js 禁 eval 调用（CSP unsafe-eval 未授权）");
        assertTrue(appJs.contains("\"/console/epub.min.js\""), "epub 阅读器资产经 app.js 动态加载（DC3 死依赖治理后的设计形态）");
        // 2026-12-16 EPUB 白屏修复固化：epub.js 为 UMD 构建依赖外部 JSZip 解包，缺失时静默解包失败（白屏）。
        assertTrue(appJs.contains("\"/console/jszip.min.js\""), "epub.js 依赖外部 JSZip 解包，须经 app.js 先行动态加载（2026-12-16 EPUB 白屏修复）");
        assertTrue(ConsoleResources.ASSETS.contains("jszip.min.js"), "jszip.min.js 须在资产白名单内（/console/jszip.min.js 可直出）");
        // 2026-12-16 EPUB CSP 修复固化：CSP connect-src 'self' 拦 blob: 的 fetch/XHR（对照实证：
        // 同一 blob 在 about:blank 可 fetch、/console 被拒），blob URL 交给 ePub() 解包永不完成
        //（book 不 archived、无 iframe、无报错）。EPUB 改直传 Blob（非字符串→openEpub 分支）。
        // iframe src=blob 不受该 CSP 拦截（对照实证 onload 正常），PDF 保留 blob URL。
        assertTrue(appJs.contains("ePub(content)"), "EPUB 须把 Blob 直传 ePub()（CSP connect-src 'self' 拦 blob: URL fetch）");
        assertFalse(appJs.contains("ePub(url)"), "EPUB 禁把 blob URL 字符串交给 ePub()（解包被 CSP 拦、永不完成）");
        assertTrue(appJs.contains("renderEpub(epubContent"), "EPUB 内容须以 Blob 变量传入 renderEpub");
        // 2026-12-16 进度百分比修复固化：locations 未生成时 percentageFromLocation 恒返 0
        //（实证：跨章翻页 CFI 在变而百分比恒 0%），须在 relocated 后触发生成。
        assertTrue(appJs.contains("locations.generate(750)"), "进度百分比须生成 locations（未生成时 total=0 恒返 0%）");
        // V1：视频条目「所属库」列（usability-audit Compare 任务）。
        assertTrue(s.contains("<th data-i18n=\"所属库\">所属库</th>"), "视频条目应有所属库列（usability-audit V1；i18n 后带 data-i18n）");
    }
}
