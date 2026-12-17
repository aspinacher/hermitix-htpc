package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.WebResources;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.Locale;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 内置 Web 资源路由：首页 HTML 与离线 hls.js 必须可用。 */
class WebResourcesTest {

    @Test
    void indexReturnsNonEmptyHtml() {
        byte[] html = WebResources.index();
        assertNotNull(html, "index() 不得为 null");
        assertTrue(html.length > 0, "index() 不得为空");
        String text = new String(html, StandardCharsets.UTF_8);
        assertTrue(text.toLowerCase(Locale.ROOT).contains("<html"), "首页应为 HTML 文档");
        // 第271轮：可配置应用标题（品牌）——遗留旧名 "Hermit Media" 移除；player.js 从公开端点取配置标题。
        assertTrue(text.contains("Hermitix HTPC"), "默认应用标题存在（可配置品牌回落值）");
        assertFalse(text.contains("Hermit Media"), "遗留品牌名 Hermit Media 不得残留");
        // 第248轮·CSP 修复：播放器页逻辑从内联脚本外置为 web/player.js（内联脚本被
        // script-src 'self' 全拦，整页不工作）。能力断言随之改为对准 player() 资源。
        byte[] js = WebResources.player();
        assertNotNull(js, "player() 不得为 null（CSP 修复：播放器逻辑必须外置）");
        assertTrue(js.length > 0, "player() 不得为空");
        String jtext = new String(js, StandardCharsets.UTF_8);
        assertTrue(jtext.contains("URLSearchParams"), "播放器页应支持 ?item= 深链定位（网页版闭环）");
        assertTrue(jtext.contains("tryRefreshToken") && jtext.contains("/api/auth/refresh"),
            "播放器页应有 token 自动刷新（30 分钟过期续期）");
        assertTrue(jtext.contains("function esc(s)"), "播放器页应有 esc()（titleRaw 用户可控，禁直拼 innerHTML）");
        assertTrue(jtext.contains("window.T = function"), "player.js 应自带 i18n T() 包装（i18n.js 只暴露 I18N）");
        // 第271轮：player.js 拉取可配置应用标题（公开端点）并用于标签页/页头/连接标签。
        assertTrue(jtext.contains("/api/public/app-title"), "player.js 应拉取可配置应用标题（公开端点）");
        assertTrue(jtext.contains("let appTitle"), "player.js 应有 appTitle 状态（连接标签优先用配置标题）");
    }

    @Test
    void playerFeaturesReturnsNonEmptyScript() {
        byte[] js = WebResources.playerFeatures();
        assertNotNull(js, "playerFeatures() 不得为 null（播放器特性外置文件必须在 jar 内）");
        assertTrue(js.length > 0, "playerFeatures() 不得为空");
        String jtext = new String(js, StandardCharsets.UTF_8);
        assertTrue(jtext.contains("function loadFavorites"), "特性文件应含 loadFavorites（player.js 挂载点运行时调用）");
    }

    @Test
    void playerAudioDeriveReturnsNonEmptyScript() {
        byte[] js = WebResources.playerAudioDerive();
        assertNotNull(js, "playerAudioDerive() 不得为 null（路径A 派生控件文件必须在 jar 内）");
        assertTrue(js.length > 0, "playerAudioDerive() 不得为空");
        String jtext = new String(js, StandardCharsets.UTF_8);
        assertTrue(jtext.contains("function appendDeriveButton"), "派生文件应含 appendDeriveButton（renderAudioList 运行时调用）");
        assertTrue(jtext.contains("audio_track_index"), "派生文件应提交 audio_track_index（服务端 -map 派生参数）");
        assertTrue(jtext.contains("pollAudioDerive"), "派生文件应含进度轮询（派生完成提示依赖）");
    }
    @Test
    void hlsReturnsNonEmptyScript() {
        byte[] js = WebResources.hls();
        assertNotNull(js, "hls() 不得为 null（jar 内应带离线 hls.js）");
        assertTrue(js.length > 0, "hls() 不得为空");
    }
}
