package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.http.ApiException;
import com.bb_docs.hermitix.server.http.Ctx;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/// 包目录 / 模拟器注册表 / Steam 代理。
public final class CatalogRoutes {
    private CatalogRoutes() {}

    private static final HttpClient HTTP = HttpClient.newBuilder()
            .connectTimeout(Duration.ofSeconds(10))
            .build();
    private static final ConcurrentHashMap<String, long[]> CACHE_STAMP = new ConcurrentHashMap<>();
    private static final ConcurrentHashMap<String, String> CACHE = new ConcurrentHashMap<>();

    public static void packages(Ctx ctx) {
        String os = ctx.query("os", "");
        String arch = ctx.query("arch", "");
        String channel = ctx.query("channel", "");
        // 从 packages + package_releases 读（MVP：结构化空目录 + 模板数据）
        ctx.json(200, Map.of("packages", List.of(), "releases", List.of()));
    }

    public static void emulatorTemplates(Ctx ctx) {
        String os = ctx.query("os", "");
        String arch = ctx.query("arch", "");
        // 从 emulator_profile_templates 读 global 模板
        var rows = com.bb_docs.hermitix.server.db.Templates.list(os, arch);
        ctx.json(200, Map.of("templates", rows));
    }

    public static void steamAppDetails(Ctx ctx) {
        String appid = ctx.param("appid");
        var cached = CACHE.get(appid);
        var stamp = CACHE_STAMP.get(appid);
        long now = System.currentTimeMillis();
        if (cached != null && stamp != null && now - stamp[0] < 24L * 3600 * 1000) {
            ctx.json(200, Map.of("appid", appid, "data", cached));
            return;
        }
        Exception last = null;
        for (int attempt = 1; attempt <= 3; attempt++) {
            try {
                var req = HttpRequest.newBuilder()
                        .uri(URI.create("https://store.steampowered.com/api/appdetails?appids=" + appid))
                        .timeout(Duration.ofSeconds(30))
                        .header("User-Agent", "hermitix-lobby/0.1")
                        .GET()
                        .build();
                var resp = HTTP.send(req, HttpResponse.BodyHandlers.ofString());
                if (resp.statusCode() != 200) {
                    throw new IllegalStateException("store api " + resp.statusCode());
                }
                CACHE.put(appid, resp.body());
                CACHE_STAMP.put(appid, new long[]{now});
                ctx.json(200, Map.of("appid", appid, "data", resp.body()));
                return;
            } catch (Exception e) {
                last = e;
                System.err.println("[steam] attempt " + attempt + " failed: " + e);
            }
        }
        throw ApiException.external("Steam Store API 不可用：" + (last == null ? "unknown" : last.getMessage()));
    }
}