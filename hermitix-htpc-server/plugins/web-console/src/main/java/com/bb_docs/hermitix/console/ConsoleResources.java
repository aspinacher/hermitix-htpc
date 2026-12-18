package com.bb_docs.hermitix.console;

import java.io.IOException;
import java.io.InputStream;
import java.util.List;
import java.util.Set;

import com.bb_docs.hermitix.server.api.http.ApiException;

/**
 * 控制台静态资源（CP-10 FP-C104 资源挂载规范）：jar 内 classpath 单文件 SPA（web/index.html）。
 * 资源随插件 jar 分发；路由层把 /console/ 与 /console/{path}（SPA 回退）都指向 index()，
 * 白名单内的脚本资产（app.js 及 js/ 拆分模块、epub.min.js/jszip.min.js/qrcode.js 等）经 asset() 按 MIME text/javascript 直出。
 */
public final class ConsoleResources {

    /**
     * 可直出的静态脚本资产白名单（均随 jar 内 /web/ 分发；不在白名单的路径一律走 SPA 回退）。
     * app.js=控制台主脚本（第 155 轮从 index.html 内联外置：CSP script-src self 会阻断内联
     * <script>，整页 JS 不执行=页面死壳；外置后同源外链脚本合规）。
     */
    // 2026-12-16 批1：app.js 模块化拆分扩容（主册 §3.4）——4 项 → 19 项（i18n + js/15 拆分模块 + app + epub + jszip）。
    // Set.of 变参上限 10，超限必须 Set.copyOf(List.of(…))。marked.min.js 死资产已删（主册 6.1，javadoc 同步修正）。
    // 2026-12-16 收尾批（com-shell）：C6 二维码库 qrcode.js（MIT qrcode-generator@2.0.4，vendor 落点同 epub/jszip）
    // + COM-04/COM-11 首页新模块 js/view-home-search.js / js/view-home-continue.js——19 项 → 22 项。
    // 2026-12-16 COM-05 B4（通知中心前端批）：js/view-notifications.js（铃铛+面板+30s 轮询+全视图）——22 项 → 23 项。
    // 2026-12-16 G6 B5（LMS 课程前端批）：js/view-lms.js（学习域第四子导航「课程」：列表/详情/创建/报名/成员）——23 项 → 24 项。
    // 2026-12-16 G6 B5b（LMS 深化批）：js/view-lms-edit.js（章节/课时结构编辑 + 作业提交/批改）+
    // js/view-lms-exam.js（考试尝试流程：开考/答卷/交卷/评分 + 教师主观题批改）——24 项 → 26 项。
    // 2026-12-16 COM-12 B4（家长控制治理 UI 批）：js/view-parental.js（在管儿童/策略配置/使用报告/分级管理四区块）——26 项 → 27 项。
    // 2026-12-16 LRN-10 L3（学习督导区块五批）：js/view-supervision.js（四口径督导面板；view-parental 722/800 行余量不足，新文件批）——27 项 → 28 项。
    // 2026-12-16 KTV 批（web-console 音乐 KTV 模式）：js/music-ktv.js（沉浸式大字歌词；domain-music.js 793/800 余量不足，新文件批）——28 项 → 29 项。
    // 2026-12-17 其他域 P0 批（书籍阅读器目录/高亮 + 音乐最近播放）：js/reader-annotate.js（EPUB 目录导航+选中高亮→笔记；
    // view-reader.js 654/800 余量不足，新文件批）+ js/music-history.js（最近播放 UI；domain-music.js 793/800 余量不足）——29 项 → 31 项。
    // 2026-12-17 媒体域批（歌词 1:N 多版本切换）：js/music-lyrics.js（歌词面板版本下拉/多版本编辑；domain-music.js 仅 1 行委托触点）——31 项 → 32 项。
    // 2026-12-17 第278轮·界面整备批（列表平铺切换）：js/view-mode.js（切换共享件）+ js/music-tiles.js + js/docs-tiles.js
    // （domain-music 794/800、domain-docs 763/800 余量不足→新文件批）——32 项 → 35 项；
    // 2026-12-17 第280轮·全局chrome修复批（R2 行钮收编）：js/row-overflow.js（行「更多 ▾」溢出菜单助手；
    // books/video 无 openTrackMore 雏形、domain-music.js 799/800 触顶→新文件批）——36 项 → 37 项。
    // 另补 js/view-lms-list.js：LRN-01 浏览批自 view-lms.js 拆分时漏挂白名单（index.html 外链已引用 →
    // 运行时 /console/js/view-lms-list.js 走 SPA 回退拿到 HTML=text/javascript 死脚本，LMS 课程列表在生产 jar 失效；
    // harness 直读文件收集脚本故从未暴露）——本批一并修复 → 36 项。
    // 2026-12-17 第281轮·照片查看器批：js/photo-viewer.js（专用全视口照片灯箱；showDetail 改接离开共享模态——
    // domain-photos.js 792/800 余量不足→新文件批）——37 项 → 38 项。
    // 2026-12-17 第281轮·侧栏创建流批：js/sidebar-create.js（相册组头 ＋ 内联建相册 / 相册行与分类行 ＋ 内联建分类；
    // domain-photos.js 716/800 余量不足＋本批增量触顶→新文件批）——38 项 → 39 项。
    // 2026-12-18 第283轮·全页清扫批：js/list-flat.js（列表平铺覆盖补全：歌单管理/想读清单/通知列表 CSS 容器类切换 + 播放历史平铺卡片；
    // view-mode.js 先例的新文件批）——39 项 → 40 项。
    // 2026-12-18 第286轮审计修复批（C1-1 行数铁律）：js/settings-storage.js（存储配置管理 profile CRUD/测试连接/表单
    // 自 view-settings.js 807>800 拆块；四件套接线先例=photo-viewer 批：ASSETS + script 表 + app.js 别名 + harness probes）——40 项 → 41 项。
    // 2026-12-18 第290轮·侧栏折叠批（用户口径「左侧导航栏的相册不能折叠」）：js/photo-sidebar-tree.js
    // （侧栏树自 domain-photos.js 786/800 拆块 + 相册级/组级折叠 + 折叠态持久化 + 展开懒加载子树；
    // 四件套接线先例=settings-storage 批：ASSETS + script 表 + app.js 别名 + harness probes）——41 项 → 42 项。
    // 2026-12-18 第295轮·相册密码模态竞态修复批：js/domain-photos-album-pw.js（相册密码面自 domain-photos-albums.js
    // 783/800 拆块 + 模态单实例/epoch 守卫 + 解锁确定性串行；四件套接线先例=photo-sidebar-tree 批：
    // ASSETS + script 表 + HX.photos 同名注册（app.js 别名表零改动）+ harness probes）——42 项 → 43 项。
    public static final Set<String> ASSETS = Set.copyOf(List.of(
        "app.js", "epub.min.js", "i18n.js", "jszip.min.js", "qrcode.js",
        "js/core.js", "js/shell.js",
        "js/domain-video.js", "js/domain-photos.js", "js/domain-photos-albums.js", "js/domain-photos-album-pw.js",
        "js/domain-music.js", "js/music-ktv.js", "js/music-lyrics.js", "js/music-history.js", "js/domain-books.js", "js/domain-learn.js",
        "js/domain-docs.js", "js/domain-games.js", "js/domain-games-rooms.js",
        "js/view-home.js", "js/view-home-search.js", "js/view-home-continue.js",
        "js/view-settings.js", "js/settings-storage.js", "js/view-reader.js", "js/reader-annotate.js", "js/view-sys.js",
        "js/view-notifications.js", "js/view-lms.js",
        "js/view-lms-edit.js", "js/view-lms-exam.js", "js/view-parental.js",
        "js/view-supervision.js",
        "js/view-lms-list.js", "js/view-mode.js", "js/music-tiles.js", "js/docs-tiles.js",
        "js/row-overflow.js", "js/photo-viewer.js", "js/sidebar-create.js", "js/list-flat.js",
        "js/photo-sidebar-tree.js",
        // 2026-12-19 第306轮·酷狗风格音乐播放批：js/music-player-ui.js（播放页=封面位+歌词面板+控制区+队列；
        // music-history.js 尾部动态注入器加载，自包含 IIFE 暴露 HX.musicPlayer，无 app.js 别名需求）——43 项 → 44 项。
        "js/music-player-ui.js"));

    private static final byte[] INDEX = load("/web/index.html");

    private ConsoleResources() {
    }

    /** 控制台首页 HTML；资源缺失返回 null（路由层 404）。 */
    public static byte[] index() {
        return INDEX;
    }

    /** 白名单脚本资产字节；路径不在白名单或资源缺失返回 null（调用方回退 index）。 */
    public static byte[] asset(String path) {
        if (path == null || !ASSETS.contains(path)) {
            return null;
        }
        return load("/web/" + path);
    }

    private static byte[] load(String resource) {
        try (InputStream in = ConsoleResources.class.getResourceAsStream(resource)) {
            if (in == null) {
                return null;
            }
            // P1-4：有界读替代 readAllBytes——jar 内资源超 128MB 上限=打包配置错误，
            // 按既有「资源缺失」语义回落 null（路由层 404/SPA 回退），不把类初始化炸穿
            return com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        } catch (IOException | ApiException failure) {
            return null;
        }
    }
}
