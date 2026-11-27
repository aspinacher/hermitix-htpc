package com.bb_docs.hermitix.server.scrape;

import java.net.URI;
import java.net.URLEncoder;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.time.LocalDateTime;
import java.util.Map;
import java.util.concurrent.Semaphore;

/// ScreenScraper 元数据抓取（T-E8-07）。
/// 纯逻辑：HTTP(JDK HttpClient, 虚拟线程) + 限流(1 并发 + 间隔 1.1s) + 错误分类。
/// 对标 Romm ScreenscraperMetadataHandler；API 调研见 docs/规格说明/屏幕抓取.md。
public final class ScreenscraperService {

    public enum Err { NOT_CONFIGURED, CREDENTIALS_INVALID, RATE_LIMITED, UNREACHABLE, NOT_FOUND, PARSE }

    public record ScrapeResult(String title, String summary, String coverUrl, String releaseDate,
                               String rating, String publisher, String cacheKey) {}

    public sealed interface Outcome {
        record Hit(ScrapeResult result) implements Outcome {}
        record Miss(Err error, String detail) implements Outcome {}
    }

    private static final Semaphore PERMIT = new Semaphore(1);
    private volatile long lastRequestAt;
    private volatile String regionPref = "cn,us,jp,eus,eu,wor";

    private final String baseUrl;
    private final String devid;
    private final String devPassword;
    private final String ssUser;
    private final String ssPassword;
    private final CacheStore cache;
    private final HttpClient http;

    public interface CacheStore {
        /// 命中返回 payload JSON（未过期），否则 null
        String get(String cacheKey);
        void put(String cacheKey, String payloadJson);
    }

    public ScreenscraperService(String baseUrl, String devid, String devPassword,
                                String ssUser, String ssPassword, CacheStore cache) {
        this.baseUrl = baseUrl == null ? "https://www.screenscraper.fr" : baseUrl;
        this.devid = devid;
        this.devPassword = devPassword;
        this.ssUser = ssUser;
        this.ssPassword = ssPassword;
        this.cache = cache;
        this.http = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(8)).build();
    }

    /// 是否已配置（dev 凭据必须；ssuser/sspassword 可选但配额更高）
    public boolean configured() {
        return devid != null && !devid.isBlank() && devPassword != null && !devPassword.isBlank();
    }

    public Outcome fetch(String romName, String md5, int systemId) {
        return fetch(romName, md5, systemId, "cn,us,jp,eus,eu,wor");
    }

    public Outcome fetch(String romName, String md5, int systemId, String regionPref) {
        this.regionPref = regionPref == null || regionPref.isBlank() ? "cn,us,jp,eus,eu,wor" : regionPref;
        String cacheKey = (md5 == null || md5.isBlank() ? romName : md5) + ":screenscraper";
        String cached = cache.get(cacheKey);
        if (cached != null) {
            return decodeCached(cached, cacheKey);
        }
        if (!configured()) {
            return new Outcome.Miss(Err.NOT_CONFIGURED, "ScreenScraper 凭据未配置（设置页或 HERMITIX_SSUSER/HERMITIX_SSPASSWORD）");
        }
        // 限流：1 并发 + 距上次请求 ≥1.1s
        try {
            PERMIT.acquire();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return new Outcome.Miss(Err.RATE_LIMITED, "interrupted");
        }
        try {
            long since = System.currentTimeMillis() - lastRequestAt;
            if (since < 1100) {
                try { Thread.sleep(1100 - since); } catch (InterruptedException ie) { Thread.currentThread().interrupt(); }
            }
            lastRequestAt = System.currentTimeMillis();
            return doFetch(romName, md5, systemId, cacheKey);
        } finally {
            PERMIT.release();
        }
    }

    private Outcome doFetch(String romName, String md5, int systemId, String cacheKey) {
        String q = "?devid=" + enc(devid)
                + "&devpassword=" + enc(devPassword)
                + "&softname=hermitix-lobby"
                + "&output=json"
                + "&romnom=" + enc(romName == null ? "" : romName)
                + (md5 == null || md5.isBlank() ? "" : "&rommd5=" + enc(md5))
                + (systemId > 0 ? "&systemeid=" + systemId : "")
                + (ssUser != null && !ssUser.isBlank() ? "&ssuser=" + enc(ssUser) + "&sspassword=" + enc(ssPassword == null ? "" : ssPassword) : "");
        HttpRequest req;
        try {
            req = HttpRequest.newBuilder(URI.create(baseUrl + "/api2/jeuInfo.php" + q))
                    .timeout(Duration.ofSeconds(15))
                    .header("User-Agent", "hermitix-lobby/0.1")
                    .GET().build();
        } catch (Exception e) {
            return new Outcome.Miss(Err.UNREACHABLE, e.getMessage());
        }
        HttpResponse<String> resp;
        try {
            resp = http.send(req, HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
        } catch (java.net.http.HttpTimeoutException e) {
            return new Outcome.Miss(Err.UNREACHABLE, "timeout");
        } catch (Exception e) {
            return new Outcome.Miss(Err.UNREACHABLE, e.getMessage());
        }
        if (resp.statusCode() == 429) {
            return new Outcome.Miss(Err.RATE_LIMITED, "HTTP 429");
        }
        String body = resp.body();
        if (body == null || body.isBlank()) {
            return new Outcome.Miss(Err.NOT_FOUND, "empty body");
        }
        if (body.contains("Login error")) {
            return new Outcome.Miss(Err.CREDENTIALS_INVALID, "SS Login error");
        }
        return parse(body, cacheKey);
    }

    /// 解析 response.jeu（Jackson 轻量 Map 访问）
    @SuppressWarnings("unchecked")
    Outcome parse(String json, String cacheKey) {
        try {
            var om = new com.fasterxml.jackson.databind.ObjectMapper();
            var root = (Map<String, Object>) om.readValue(json, Map.class);
            var response = (Map<String, Object>) root.get("response");
            if (response == null || response.get("jeu") == null) {
                return new Outcome.Miss(Err.NOT_FOUND, "no jeu");
            }
            var jeu = (Map<String, Object>) response.get("jeu");
            String title = str(jeu, "titreglobal");
            String summary = str(jeu, "synopsis");
            String releaseDate = str(jeu, "dates");
            String rating = str(jeu, "note");
            String publisher = str(jeu, "developpeur");
            String coverUrl = "";
            if (jeu.get("medias") instanceof java.util.List<?> medias && !medias.isEmpty()) {
                // region 偏好优先（v0.1.21）：按 regionPref 顺序匹配 box-2D；无匹配回落首个 box-2D
                for (String rg : regionPref.split(",")) {
                    for (var m : medias) {
                        if (m instanceof Map<?, ?> mm
                                && "box-2D".equals(String.valueOf(mm.get("type")))
                                && String.valueOf(mm.get("region")).equalsIgnoreCase(rg.trim())) {
                            coverUrl = String.valueOf(mm.get("url"));
                            break;
                        }
                    }
                    if (!coverUrl.isBlank()) break;
                }
                if (coverUrl.isBlank()) {
                    for (var m : medias) {
                        if (m instanceof Map<?, ?> mm && "box-2D".equals(String.valueOf(mm.get("type")))) {
                            coverUrl = String.valueOf(mm.get("url"));
                            break;
                        }
                    }
                }
            }
            var res = new ScrapeResult(title, summary, coverUrl, releaseDate, rating, publisher, cacheKey);
            // 缓存（30 天 TTL）
            cache.put(cacheKey, om.writeValueAsString(Map.of(
                    "title", title, "summary", summary, "coverUrl", coverUrl,
                    "releaseDate", releaseDate, "rating", rating, "publisher", publisher,
                    "cachedAt", LocalDateTime.now().toString())));
            return new Outcome.Hit(res);
        } catch (Exception e) {
            return new Outcome.Miss(Err.PARSE, e.getMessage());
        }
    }

    @SuppressWarnings("unchecked")
    private Outcome decodeCached(String payload, String cacheKey) {
        try {
            var om = new com.fasterxml.jackson.databind.ObjectMapper();
            var m = (Map<String, Object>) om.readValue(payload, Map.class);
            var res = new ScrapeResult(str(m, "title"), str(m, "summary"), str(m, "coverUrl"),
                    str(m, "releaseDate"), str(m, "rating"), str(m, "publisher"), cacheKey);
            return new Outcome.Hit(res);
        } catch (Exception e) {
            return new Outcome.Miss(Err.PARSE, "cache: " + e.getMessage());
        }
    }

    private static String str(Map<String, Object> m, String k) {
        Object v = m.get(k);
        return v == null ? "" : String.valueOf(v);
    }

    /// 封面图下载（media url → bytes；失败返回 null）
    public byte[] downloadCover(String url) {
        try {
            var req = HttpRequest.newBuilder(URI.create(url)).timeout(Duration.ofSeconds(20)).GET().build();
            var resp = http.send(req, HttpResponse.BodyHandlers.ofByteArray());
            return resp.statusCode() == 200 ? resp.body() : null;
        } catch (Exception e) {
            return null;
        }
    }

    private static String enc(String s) {
        return URLEncoder.encode(s == null ? "" : s, StandardCharsets.UTF_8);
    }
}
