package com.bb_docs.hermitix.media.net;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 访问控制规则测试：免鉴权白名单与 token 提取 */
class AuthGuardTest {

    private static String[] segs(String path) {
        String p = path.startsWith("/") ? path.substring(1) : path;
        return p.isEmpty() ? new String[0] : p.split("/");
    }

    @Test
    @DisplayName("发现 / 探活 / 扫码握手免鉴权")
    void publicPaths() {
        assertTrue(AuthGuard.isPublic(segs("api/discover")));
        assertTrue(AuthGuard.isPublic(segs("api/health")));
        assertTrue(AuthGuard.isPublic(segs("api/auth/pair")));
        assertTrue(AuthGuard.isPublic(segs("api/auth/pair/abc123")));
        assertTrue(AuthGuard.isPublic(segs("api/auth/pair/abc123/bind")));
    }

    @Test
    @DisplayName("媒体 / 分类 / 转码等业务接口需要鉴权")
    void protectedPaths() {
        assertFalse(AuthGuard.isPublic(segs("api/media")));
        assertFalse(AuthGuard.isPublic(segs("api/media/1/play")));
        assertFalse(AuthGuard.isPublic(segs("api/media/1/stream")));
        assertFalse(AuthGuard.isPublic(segs("api/categories")));
        assertFalse(AuthGuard.isPublic(segs("api/libraries/1/scan")));
        assertFalse(AuthGuard.isPublic(segs("api/transcode")));
        assertFalse(AuthGuard.isPublic(segs("api/playback/record")));
    }

    @Test
    @DisplayName("非 /api 路径放行给 404 处理")
    void nonApiPaths() {
        assertTrue(AuthGuard.isPublic(segs("")));
        assertTrue(AuthGuard.isPublic(segs("favicon.ico")));
    }

    @Test
    @DisplayName("Authorization 支持 Bearer 前缀与裸 token")
    void tokenFromHeader() {
        assertEquals("t1", AuthGuard.tokenOf(headers("Bearer t1"), Map.of()));
        assertEquals("t2", AuthGuard.tokenOf(headers("bearer   t2  "), Map.of()));
        assertEquals("t3", AuthGuard.tokenOf(headers("t3"), Map.of()));
        assertNull(AuthGuard.tokenOf(headers("Bearer   "), Map.of()));
    }

    @Test
    @DisplayName("播放器场景可用 ?token= 查询参数")
    void tokenFromQuery() {
        assertEquals("q1", AuthGuard.tokenOf(Map.of(), Map.of("token", "q1")));
        assertNull(AuthGuard.tokenOf(Map.of(), Map.of()));
        assertNull(AuthGuard.tokenOf(Map.of(), Map.of("token", "  ")));
    }

    @Test
    @DisplayName("请求头缺失时不应抛异常")
    void missingHeaders() {
        assertNull(AuthGuard.tokenOf(null, null));
        assertNull(AuthGuard.tokenOf(Map.of(), Map.of()));
    }

    private static Map<String, List<String>> headers(String value) {
        Map<String, List<String>> map = new LinkedHashMap<>();
        map.put("authorization", List.of(value));
        return map;
    }
}
