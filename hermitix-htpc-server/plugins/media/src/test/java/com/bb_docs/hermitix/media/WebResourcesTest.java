package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.WebResources;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.Locale;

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
        assertTrue(text.contains("URLSearchParams"), "播放器页应支持 ?item= 深链定位（网页版闭环）");
        assertTrue(text.contains("tryRefreshToken") && text.contains("/api/auth/refresh"),
            "播放器页应有 token 自动刷新（30 分钟过期续期）");
        assertTrue(text.contains("function esc(s)"), "播放器页应有 esc()（titleRaw 用户可控，禁直拼 innerHTML）");
    }

    @Test
    void hlsReturnsNonEmptyScript() {
        byte[] js = WebResources.hls();
        assertNotNull(js, "hls() 不得为 null（jar 内应带离线 hls.js）");
        assertTrue(js.length > 0, "hls() 不得为空");
    }
}
