package com.bb_docs.hermitix.server.scrape;

import static org.junit.jupiter.api.Assertions.*;

import com.sun.net.httpserver.HttpServer;
import java.net.InetSocketAddress;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.Test;

/// ScreenScraper 抓取测试：本地 HTTP 夹具模拟 命中/未命中/限流/凭据无效/超时；不依赖真实凭据。
class ScreenscraperServiceTest {

    static ScreenscraperService.CacheStore memCache() {
        return new ScreenscraperService.CacheStore() {
            final java.util.Map<String, String> m = new java.util.concurrent.ConcurrentHashMap<>();
            final java.util.Set<String> expired = java.util.concurrent.ConcurrentHashMap.newKeySet();
            public String get(String k) { return expired.contains(k) ? null : m.get(k); }
            public void put(String k, String v) { m.put(k, v); }
        };
    }

    static HttpServer stub(String path, int status, String body, AtomicInteger hitsOut) throws Exception {
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        AtomicInteger hits = new AtomicInteger();
        s.createContext(path, ex -> {
            hitsOut.incrementAndGet();
            ex.getResponseHeaders().add("Content-Type", "application/json");
            byte[] b = body.getBytes("UTF-8");
            ex.sendResponseHeaders(status, b.length);
            try (var os = ex.getResponseBody()) { os.write(b); }
        });
        s.start();
        return s;
    }

    static final String HIT_JSON = """
        {"response":{"jeu":{"titreglobal":"Super Mario Bros.","synopsis":"It's-a Mario","dates":"1985","note":"18","developpeur":"Nintendo","medias":[{"type":"box-2D","url":"http://x/cover.png"}]}}}
        """;

    @Test
    void hitParsesJeuAndCaches() throws Exception {
        AtomicInteger hits = new AtomicInteger();
        HttpServer s = stub("/api2/jeuInfo.php", 200, HIT_JSON, hits);
        var store = memCache();
        var svc = new ScreenscraperService("http://127.0.0.1:" + s.getAddress().getPort(), "dev", "pw", "", "", store);
        var out = svc.fetch("mario.nes", null, 7);
        assertInstanceOf(ScreenscraperService.Outcome.Hit.class, out);
        var hit = ((ScreenscraperService.Outcome.Hit) out).result();
        assertEquals("Super Mario Bros.", hit.title());
        assertEquals("http://x/cover.png", hit.coverUrl());
        // 第二次命中缓存：stub 计数不再增长
        svc.fetch("mario.nes", null, 7);
        assertEquals(1, hits.get(), "second call must hit cache, not upstream");
        s.stop(0);
    }

    @Test
    void notFoundClassified() throws Exception {
        HttpServer s = stub("/api2/jeuInfo.php", 200, "{}", new AtomicInteger());
        var svc = new ScreenscraperService("http://127.0.0.1:" + s.getAddress().getPort(), "dev", "pw", "", "", memCache());
        var out = svc.fetch("zzz.nes", null, 7);
        var miss = assertInstanceOf(ScreenscraperService.Outcome.Miss.class, out);
        assertEquals(ScreenscraperService.Err.NOT_FOUND, miss.error());
        s.stop(0);
    }

    @Test
    void rateLimitedClassified() throws Exception {
        HttpServer s = stub("/api2/jeuInfo.php", 429, "too many", new AtomicInteger());
        var svc = new ScreenscraperService("http://127.0.0.1:" + s.getAddress().getPort(), "dev", "pw", "", "", memCache());
        var out = svc.fetch("x.nes", null, 7);
        var miss = assertInstanceOf(ScreenscraperService.Outcome.Miss.class, out);
        assertEquals(ScreenscraperService.Err.RATE_LIMITED, miss.error());
        s.stop(0);
    }

    @Test
    void credentialsInvalidClassified() throws Exception {
        HttpServer s = stub("/api2/jeuInfo.php", 200, "Erreur##Login error", new AtomicInteger());
        var svc = new ScreenscraperService("http://127.0.0.1:" + s.getAddress().getPort(), "dev", "pw", "", "", memCache());
        var out = svc.fetch("x.nes", null, 7);
        var miss = assertInstanceOf(ScreenscraperService.Outcome.Miss.class, out);
        assertEquals(ScreenscraperService.Err.CREDENTIALS_INVALID, miss.error());
        s.stop(0);
    }

    @Test
    void unreachableClassified() throws Exception {
        var svc = new ScreenscraperService("http://127.0.0.1:1", "dev", "pw", "", "", memCache());
        var out = svc.fetch("x.nes", null, 7);
        var miss = assertInstanceOf(ScreenscraperService.Outcome.Miss.class, out);
        assertEquals(ScreenscraperService.Err.UNREACHABLE, miss.error());
    }

    @Test
    void notConfiguredClassified() {
        var svc = new ScreenscraperService("http://x", "", "", "", "", memCache());
        var out = svc.fetch("x.nes", null, 7);
        var miss = assertInstanceOf(ScreenscraperService.Outcome.Miss.class, out);
        assertEquals(ScreenscraperService.Err.NOT_CONFIGURED, miss.error());
        assertFalse(svc.configured());
    }

    @Test
    void regionPreferencePicked() {
        var svc = new ScreenscraperService("http://x", "dev", "pw", "", "", memCache());
        // 直接测 parse 路径：构造带 region 的 medias
        String json = "{\"response\":{\"jeu\":{\"titreglobal\":\"T\",\"medias\":[{\"type\":\"box-2D\",\"region\":\"us\",\"url\":\"http://us.png\"},{\"type\":\"box-2D\",\"region\":\"jp\",\"url\":\"http://jp.png\"}]}}}";
        var out = svc.parse(json, "k:region-test");
        var hit = assertInstanceOf(ScreenscraperService.Outcome.Hit.class, out);
        assertEquals("http://us.png", hit.result().coverUrl(), "默认偏好 cn,us,jp：us 先于 jp");
    }

}
