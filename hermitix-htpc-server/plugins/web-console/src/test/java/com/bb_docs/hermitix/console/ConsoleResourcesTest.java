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
        assertTrue(s.contains("Hermitix 控制台"), "标题存在");
        assertTrue(s.contains("api/auth/login"), "登录调用存在（FP-C101）");
        assertTrue(s.contains("/health"), "健康拉取存在（FP-C102）");
        assertTrue(s.contains("/api/audit/events"), "审计查询存在");
        assertTrue(s.contains("api/libraries"), "视频库管理存在（Q-P53 网页版方向）");
        assertTrue(s.contains("api/media/upload"), "视频上传入口存在（网页版方向）");
        assertTrue(s.contains("api/transcode"), "转码管理存在（网页版方向）");
        assertTrue(s.contains("loadMyTranscodeTasks"), "转码任务列表存在（不再只按 ID 手动查）");
        assertTrue(s.contains("m.titleRaw"), "条目标题须用模型字段 titleRaw（MediaItem 无 title，禁猜字段名）");
        assertTrue(s.contains("makePager("), "统一分页助手存在（usability-audit 分页族五视图同款修复）");
        assertTrue(s.contains("auditPager") && s.contains("photoPager") && s.contains("musicPager")
            && s.contains("shelfPager") && s.contains("historyPager"),
            "五分页器实例齐备（审计/照片/音乐/书架/播放历史——原五视图硬编码 limit 无翻页）");
        assertTrue(s.contains("body.data && body.data.items"), "docs 列表按实测形状 {code,data:{items}} 解析");
        assertTrue(s.contains("(b.format || \"-\").toUpperCase()"), "books format 同标准防崩（models 不保证非空）");
        assertTrue(s.contains("shelfZero"), "Carbon 空态两分：书籍有「过滤零结果」态（区分初始空）");
        assertTrue(s.contains("videoItemZero"), "Carbon 空态两分：视频条目有「过滤零结果」态（区分初始空）");
        assertTrue(s.contains("function failMsg"), "错误态统一呈现存在（Cloudscape 三态规范的错误态）");
        assertTrue(s.contains("function esc(s)"), "XSS 防护 esc() 助手存在（用户可控字段进 innerHTML 前转义）");
        assertTrue(s.contains("aria-label=\"用户名\""), "关键输入有 aria-label（G4 placeholder 不当标签）");
        assertTrue(s.contains("tabIndex = 0"), "任务行键盘可及性（T3 tabindex+role+Enter/Space）");
        assertTrue(s.contains("aria-live"), "toast 容器 aria-live（G3 读屏播报）");
        assertTrue(s.contains("esc(b.title || b.id"), "books 用户可控字段（书名/作者）esc 转义");
        assertTrue(s.contains("esc(ev.detailJson"), "审计用户可控字段（detailJson）esc 转义");
        assertTrue(s.contains("migrateInlineHandlers"), "CSP 合规迁移器存在（行内 onclick/onchange 运行时迁为 addEventListener）");
        assertTrue(s.contains("(0, eval)(code)"), "迁移执行走间接 eval（全局作用域，保顶层函数与 videoPage 赋值语义）");
        assertTrue(s.split("\\QfailMsg(\\E").length - 1 >= 6, "≥6 视图失败分支接入重试按钮（Cloudscape 错误态规范）");
        assertTrue(s.contains("api/playback/history"), "播放历史存在（网页版方向）");
        assertTrue(s.contains("videoPageInfo"), "视频条目分页信息存在（库大时不丢条目）");
        assertTrue(s.contains("videoPage = 1"), "切库/扫描/建库/上传后应重置到第 1 页");
        assertTrue(s.contains("view-video"), "视频视图存在（Q-P53 网页版方向）");
        assertTrue(
            s.contains("\"login\", \"home\", \"video\""),
            "VIEWS 路由表必须含 video（缺 dereg 会导致视图永不显示）"
        );
        assertTrue(s.contains("localStorage"), "会话保持（FP-C101）");
        assertTrue(
            s.contains("hermitix_token") && s.contains("hermitix.token"),
            "双页共享会话：两键读写并存（Q-P53 网页版方向）"
        );
        assertTrue(s.contains("/api/auth/refresh"), "token 刷新调用存在（30 分钟过期自动续期）");
        assertTrue(s.contains("hermitix_refresh"), "refresh 落盘存在（轮换后更新）");
        assertTrue(s.contains("pollTranscodeTask"), "转码进度自动轮询存在");
        assertTrue(s.contains("\"done\""), "终态集合须含 done（源码 TranscodeTask.DONE，禁猜 completed）");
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
        // L2: token 过期重登引导（第 95 轮高危）
        assertTrue(s.contains("expireSession"), "refresh 失败须清会话并回登录页（L2）");
        assertTrue(s.contains("登录已过期，请重新登录"), "过期提示文案须明确（L2）");
        // L1: 全站 Enter 提交（第 95 轮高危）
        assertTrue(s.contains("e.key !== \"Enter\""), "Enter 键提交映射表存在（L1）");
        // P1 族: historyMsg 元素与 failMsg null 护栏（第 95 轮高危 + 漏网防护）
        assertTrue(s.contains("id=\"historyMsg\""), "P1: historyMsg 元素必须在（整视图 TypeError 根因）");
        assertTrue(s.contains("if (!el) return;"), "failMsg 空值护栏存在（P1 同款族防崩）");
        // LE1: 删除成功反馈须校验 resp.ok（第 95 轮高危）
        assertTrue(s.contains("if (resp.ok) { toast(\"卡组已删除：\""), "删除卡组禁假成功（LE1）");
        // BK1/DC1/loadAlbums: 加载失败禁静默（第 95 + 129 轮，129 轮抓出漏网）
        assertTrue(s.contains("书架加载失败"), "书架加载失败可见可重试（BK1）");
        assertTrue(s.contains("文档库加载失败"), "文档库加载失败可见可重试（DC1）");
        assertTrue(s.contains("相册加载失败，请重试"), "相册加载失败禁伪装空态（129 轮漏网修复）");
        // LE6: 卡组统计列（第 122 轮，推翻契约限制误判）
        assertTrue(s.contains("<th>卡片数</th>") && s.contains("class='c-count'"), "卡组统计列存在（LE6）");
        assertTrue(s.contains("dueByDeck"), "待复习按 deckId 分组计算（LE6）");
        // BK3: PDF 禁猜页 + 明示（第 122 轮）
        assertTrue(s.contains("PDF 页码跟踪待支持"), "PDF 拿不到真实页码须明示（BK3）");
        assertTrue(s.contains("reportProgress(String(pct), pct)"), "修复 percent 参数错位（BK3 旁支 bug）");
        // P3/P5: 播放历史渲染完整性（第 135 轮修：多行 edit 曾吞掉 pos 定义致 ReferenceError，
        // node --check 只查语法、冒烟不执行渲染，两道验证都抓不到 → 针对性断言防复发）。
        assertTrue(s.contains("const pos = r.positionSeconds"), "播放历史位置列变量必须在（曾因多行 edit 丢失）");
        assertTrue(s.contains("const dur = r.durationSeconds"), "播放历史时长列变量必须在");
        // P5: 相对时间助手（第 119 轮）
        assertTrue(s.contains("function relTime"), "相对时间助手存在（P5）");
        // G5: 模态焦点管理（第 119 轮）
        assertTrue(s.contains("modalLastFocus") && s.contains("modalFocusables"), "模态焦点三件套存在（G5）");
        // G3: toast 读屏播报（第 113 轮）
        assertTrue(s.contains("aria-live=\"polite\""), "toast aria-live 播报（G3）");
        // LE3: 评分双态提示（第 114 轮）
        assertTrue(s.contains("答案已显示，再点一级评提交"), "评分按钮双态提示（LE3）");
        // T5: 转码进度条（第 114 轮）
        assertTrue(s.contains("overflow:hidden"), "转码进度条容器存在（T5）");
        // V2: 上传进度 XHR（第 114 轮）
        assertTrue(s.contains("new XMLHttpRequest"), "上传进度走 XHR（V2）");
        assertTrue(s.contains("upload.onprogress"), "单文件上传百分比（V2）");
        // PH4: 相册选择器在时间线卡工具栏（第 120 轮）
        int albumSel = s.indexOf("id=\"albumSel\"");
        int photoGrid = s.indexOf("id=\"photoGrid\"");
        assertTrue(albumSel > 0 && photoGrid > 0 && albumSel < photoGrid, "相册选择器须在照片网格之前（PH4 同卡工具栏）");
        // T4b: 轮询可见指示（第 118 轮）
        assertTrue(s.contains("tcPollIndicator"), "转码轮询可见指示（T4b）");
        // H5: 指标 chip 口径（第 116 轮）
        assertTrue(s.contains("health 探针 metrics"), "指标 chip 统计口径 title（H5）");
        // M3: 播放行高亮（第 118 轮）
        assertTrue(s.contains("tr.playing"), "音乐播放行高亮（M3）");
        // 空态两分五视图（第 111/118 轮 T4 关闭）
        for (String zero : new String[]{"photoZero", "musicZero", "shelfZero", "docsZero", "videoItemZero"}) {
            assertTrue(s.contains("id=\"" + zero + "\""), "零结果态必须在: " + zero);
        }
        // 分页族五视图接线（第 114 轮）
        for (String pager : new String[]{"photoPager", "musicPager", "shelfPager", "historyPager", "auditPager"}) {
            assertTrue(s.contains(pager + " = makePager"), "分页器实例必须在: " + pager);
        }
    }

    @Test
    void indexReferencesAssetsByAbsoluteConsolePath() {
        String s = new String(ConsoleResources.index(), StandardCharsets.UTF_8);
        // DC3：marked 死依赖已移除（预览降级 textContent）→ 断言「不再引用」而非引用。
        assertFalse(s.contains("/console/marked.min.js"), "marked 死依赖应已移除（预览降级）");
        assertTrue(s.contains("/console/epub.min.js"), "epub 资产引用为绝对 console 路径");
        // V1：视频条目「所属库」列（usability-audit Compare 任务）。
        assertTrue(s.contains("<th>所属库</th>"), "视频条目应有所属库列（usability-audit V1）");
    }
}
