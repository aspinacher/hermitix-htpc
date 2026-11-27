package com.bb_docs.hermitix.server.web;

import java.util.Map;

import com.bb_docs.hermitix.server.db.Db;
import com.bb_docs.hermitix.server.db.Q;
import com.bb_docs.hermitix.server.http.ApiException;
import com.bb_docs.hermitix.server.http.Ctx;
import com.bb_docs.hermitix.server.http.Json;
import com.bb_docs.hermitix.server.scrape.ScreenscraperService;

/// ScreenScraper 代理路由（T-E8-07，管理员）：
/// POST /api/admin/scrape/settings —— 配置 ssuser/sspassword（settings 表，env 优先）
/// GET  /api/admin/scrape/match?romName=&md5=&systemId= —— 抓取（缓存优先）
/// GET  /api/admin/scrape/settings —— 查询配置状态（脱敏）
public final class ScrapeRoutes {
    private ScrapeRoutes() {}

    private static String coversDir = "./data/packages";

    public static void init(com.bb_docs.hermitix.server.config.Config cfg) {
        coversDir = cfg.packagesDir();
    }

    public static void settings(Ctx ctx) {
        record Creds(String ssuser, String sspassword) {}
        var body = Json.read(ctx.body, Creds.class);
        String user = body.ssuser() == null ? "" : body.ssuser();
        String pass = body.sspassword() == null ? "" : body.sspassword();
        Db.inTx(s -> {
            Q.exec(s, "INSERT INTO settings(k, v) VALUES ('ssuser', ?) ON DUPLICATE KEY UPDATE v = VALUES(v)", user);
            Q.exec(s, "INSERT INTO settings(k, v) VALUES ('sspassword', ?) ON DUPLICATE KEY UPDATE v = VALUES(v)", pass);
            return null;
        });
        ctx.json(200, Map.of("ok", true));
    }

    public static void settingsGet(Ctx ctx) {
        java.util.List<Map<String, Object>> rows = Db.inTx(ss ->
            Q.list(ss, "SELECT k, v FROM settings WHERE k IN ('ssuser','sspassword')"));
        String user = "";
        boolean passSet = false;
        for (var row : rows) {
            String k = String.valueOf(row.get("k"));
            String v = String.valueOf(row.get("v"));
            if ("ssuser".equals(k)) user = v;
            if ("sspassword".equals(k) && !v.isBlank()) passSet = true;
        }
        ctx.json(200, Map.of("ssuser", user, "passwordSet", passSet));
    }

    public static void match(Ctx ctx) {
        String romName = ctx.query("romName", "");
        String md5 = ctx.query("md5", "");
        int systemId = 0;
        try { systemId = Integer.parseInt(ctx.query("systemId", "0")); } catch (Exception ignored) { }
        var cfg = credentials();
        var svc = new ScreenscraperService(null, cfg[0], cfg[1], cfg[2], cfg[3], cacheStore());
        var out = svc.fetch(romName, md5, systemId);
        if (out instanceof ScreenscraperService.Outcome.Hit h) {
            ctx.json(200, Map.of("ok", true, "result", Map.of(
                    "title", h.result().title(), "summary", h.result().summary(),
                    "coverUrl", h.result().coverUrl(), "releaseDate", h.result().releaseDate(),
                    "rating", h.result().rating(), "publisher", h.result().publisher())));
        } else if (out instanceof ScreenscraperService.Outcome.Miss m) {
            int status = switch (m.error()) {
                case NOT_CONFIGURED -> 503;
                case RATE_LIMITED, CREDENTIALS_INVALID -> 502;
                case NOT_FOUND -> 404;
                default -> 502;
            };
            ctx.json(status, Map.of("error", m.error().name(), "detail", m.detail() == null ? "" : m.detail()));
        } else {
            throw new IllegalStateException("unreachable");
        }
    }

    private static String[] credentials() {
        // env 优先（HERMITIX_SSUSER/HERMITIX_SSPASSWORD 为 dev 凭据语义，此处沿用 env 名）
        String devUser = System.getenv("HERMITIX_SSUSER");
        String devPass = System.getenv("HERMITIX_SSPASSWORD");
        if (devUser != null && !devUser.isBlank() && devPass != null && !devPass.isBlank()) {
            return new String[]{devUser, devPass, "", ""};
        }
        java.util.List<Map<String, Object>> rows = Db.inTx(s ->
            Q.list(s, "SELECT k, v FROM settings WHERE k IN ('ssuser','sspassword')"));
        String user = "";
        String pass = "";
        for (var row : rows) {
            String k = String.valueOf(row.get("k"));
            String v = String.valueOf(row.get("v"));
            if ("ssuser".equals(k)) user = v;
            if ("sspassword".equals(k)) pass = v;
        }
        // settings 语义：ssuser=dev id, sspassword=dev password（SS dev 账号）；ssuser/sspassword 高级会员参数后置
        return new String[]{user, pass, "", ""};
    }

    static ScreenscraperService.CacheStore cacheStore() {
        return new ScreenscraperService.CacheStore() {
            public String get(String key) {
                return Db.inTx(s -> {
                    var row = Q.one(s, "SELECT payload FROM metadata_cache WHERE cache_key = ? AND (expires_at IS NULL OR expires_at > NOW(6))", key);
                    return row == null ? null : String.valueOf(row.get("payload"));
                });
            }
            public void put(String key, String payload) {
                Db.inTx(s -> {
                    Q.exec(s, "INSERT INTO metadata_cache(cache_key, source, payload, fetched_at, expires_at) VALUES (?, 'screenscraper', ?, NOW(6), DATE_ADD(NOW(6), INTERVAL 30 DAY)) ON DUPLICATE KEY UPDATE payload = VALUES(payload), fetched_at = NOW(6), expires_at = VALUES(expires_at)", key, payload);
                    return null;
                });
            }
        };
    }

    // ===== v0.1.21：批量抓取 + 封面代理 =====
    private static final java.util.concurrent.atomic.AtomicBoolean BATCH_RUNNING = new java.util.concurrent.atomic.AtomicBoolean(false);
    private static volatile boolean BATCH_CANCEL = false;

    /// POST /api/admin/scrape/batch —— 后台逐 games 行抓取（romnom=title），进度/取消经 settings
    public static void batchStart(Ctx ctx) {
        if (!BATCH_RUNNING.compareAndSet(false, true)) {
            throw ApiException.validation("batch already running");
        }
        BATCH_CANCEL = false;
        setKv("scrape_batch_running", "1");
        Thread.ofVirtual().start(() -> {
            try {
                var cfg = credentials();
                var svc = new ScreenscraperService(null, cfg[0], cfg[1], cfg[2], cfg[3], cacheStore());
                var rows = Db.inTx(s -> Q.list(s, "SELECT id, title FROM games WHERE deleted = 0 AND (cover_url IS NULL OR cover_url = '' OR summary IS NULL)"));
                int total = rows.size();
                setKv("scrape_batch_total", String.valueOf(total));
                setKv("scrape_batch_done", "0");
                setKv("scrape_batch_fail", "");
                int done = 0;
                StringBuilder fails = new StringBuilder();
                for (var row : rows) {
                    if (BATCH_CANCEL) break;
                    String id = String.valueOf(row.get("id"));
                    String title = String.valueOf(row.get("title"));
                    var out = svc.fetch(title, null, 0);
                    if (out instanceof ScreenscraperService.Outcome.Hit h) {
                        String coverLocal = proxyCover(svc, h.result().coverUrl());
                        Db.inTx(s2 -> {
                            Q.exec(s2, "UPDATE games SET summary = ?, cover_url = ?, release_date = NULLIF(?, ''), rating = ?, version = version + 1, updated_at = NOW(6) WHERE id = ?",
                                h.result().summary(), coverLocal, h.result().releaseDate(), parseRating(h.result().rating()), id);
                            return null;
                        });
                    } else if (out instanceof ScreenscraperService.Outcome.Miss m && m.error() != ScreenscraperService.Err.NOT_FOUND) {
                        fails.append(title).append('(').append(m.error()).append("); ");
                    }
                    done++;
                    setKv("scrape_batch_done", String.valueOf(done));
                }
                setKv("scrape_batch_fail", fails.toString());
            } finally {
                setKv("scrape_batch_running", "0");
                BATCH_RUNNING.set(false);
            }
        });
        ctx.json(200, Map.of("ok", true));
    }

    /// GET /api/admin/scrape/batch —— 进度
    public static void batchStatus(Ctx ctx) {
        ctx.json(200, Map.of(
            "running", "1".equals(getKv("scrape_batch_running")),
            "total", num(getKv("scrape_batch_total")), "done", num(getKv("scrape_batch_done")),
            "fail", getKv("scrape_batch_fail"), "cancelRequested", BATCH_CANCEL));
    }

    /// POST /api/admin/scrape/batch/cancel
    public static void batchCancel(Ctx ctx) {
        BATCH_CANCEL = true;
        ctx.json(200, Map.of("ok", true));
    }

    /// GET /api/catalog/covers/{file} —— 封面代理（登录用户）
    public static void coverProxy(Ctx ctx) {
        String name = ctx.param("file");
        if (name == null || name.contains("..") || name.contains("/")) {
            throw ApiException.notFound("bad cover name");
        }
        var dir = java.nio.file.Path.of(coversDir, "covers");
        try {
            byte[] data = java.nio.file.Files.readAllBytes(dir.resolve(name));
            ctx.binary(200, data, name.endsWith(".png") ? "image/png" : "image/jpeg");
        } catch (Exception e) {
            throw ApiException.notFound("cover missing");
        }
    }

    static String proxyCover(ScreenscraperService svc, String url) {
        if (url == null || url.isBlank()) return "";
        try {
            byte[] img = svc.downloadCover(url);
            var dir = java.nio.file.Path.of(coversDir, "covers");
            java.nio.file.Files.createDirectories(dir);
            String name = sha1Hex(url) + (url.endsWith(".png") ? ".png" : ".jpg");
            java.nio.file.Files.write(dir.resolve(name), img);
            return "/api/catalog/covers/" + name;
        } catch (Exception e) {
            return "";
        }
    }

    private static Double parseRating(String note) {
        try { return note == null || note.isBlank() ? null : Double.parseDouble(note) / 20.0; } catch (Exception e) { return null; }
    }

    private static String getKv(String k) {
        var row = Db.inTx(s -> Q.one(s, "SELECT v FROM settings WHERE k = ?", k));
        return row == null ? "" : String.valueOf(row.get("v"));
    }

    private static void setKv(String k, String v) {
        Db.inTx(s -> { Q.exec(s, "INSERT INTO settings(k, v) VALUES (?, ?) ON DUPLICATE KEY UPDATE v = VALUES(v)", k, v); return null; });
    }

    private static long num(String v) {
        try { return Long.parseLong(v); } catch (Exception e) { return 0; }
    }

    private static String sha1Hex(String s) {
        try {
            var md = java.security.MessageDigest.getInstance("SHA-1");
            StringBuilder sb = new StringBuilder();
            for (byte b : md.digest(s.getBytes("UTF-8"))) sb.append(String.format("%02x", b));
            return sb.toString();
        } catch (Exception e) { return String.valueOf(s.hashCode()); }
    }

}
