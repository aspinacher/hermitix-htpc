package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.music.service.MusicPlaybackService;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.Map;

/**
 * COM-11 续播卡 music 域数据面（端点形态对齐 media /api/playback/record + /api/playback/history）：
 * <ul>
 *   <li>POST /api/music/playback/record —— 记录一次播放（user 作用域 upsert；body trackId 必填，
 *       positionSeconds/durationSeconds 可选；snake_case 键亦收，media media_id/item_id 双键先例）；
 *       曲目不可见=404（music SEC-02 纪律：非属主=不可见=不存在，无 403）；</li>
 *   <li>GET /api/music/playback/history —— 请求者最近播放 top N（last_played_at 倒序，带曲目信息；
 *       limit 默认 50，闭集 1~500）——续播卡 music 域数据源（view-home-continue.js）。</li>
 * </ul>
 *
 * <p>权限对齐 music 口径：读=请求者作用域（只见自己的播放记录）；写=登录用户记录自己的播放；
 * 路由 guard = MusicGuard.guard（Bearer 或 ?token=），user_id 取 MusicGuard.userIdOf。
 * <p>路由顺序纪律：/api/music/playback/* 静态段族先于 MusicEndpoints 注册（MusicPlugin.start 装配序；
 * 回归守护见 MusicPlaybackEndpointsTest）。
 */
final class MusicPlaybackEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private MusicPlaybackEndpoints() {
    }

    static void register(Router router, MusicEndpoints.Ctx c) {
        Middleware guard = MusicGuard.guard(c.auth());
        MusicPlaybackService playback = new MusicPlaybackService(c.data());
        router.post("/api/music/playback/record", guard, e -> record(e, c, playback));
        router.get("/api/music/playback/history", guard, e -> history(e, c, playback));
    }

    /** body {"trackId": "...", "positionSeconds"?: n, "durationSeconds"?: n}；trackId 缺失/空白 → 400。 */
    private static void record(HttpExchange e, MusicEndpoints.Ctx c, MusicPlaybackService playback) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        JsonNode node = readBody(e);
        String trackId = firstText(node, "trackId", "track_id");
        if (trackId == null || trackId.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 trackId");
        }
        Long position = firstLong(node, "positionSeconds", "position_seconds");
        Long duration = firstLong(node, "durationSeconds", "duration_seconds");
        playback.record(userId, trackId.trim(), position, duration);
        e.response().json(200, Map.of("status", "ok", "trackId", trackId.trim()));
    }

    /** ?limit=N（默认 50，闭集 1~500）；返回信封 data=数组（lastPlayedAt 倒序，带曲目信息）。 */
    private static void history(HttpExchange e, MusicEndpoints.Ctx c, MusicPlaybackService playback) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String raw = e.request().queryParams().get("limit");
        int limit = 50;
        if (raw != null && !raw.isBlank()) {
            try {
                limit = Integer.parseInt(raw.trim());
            } catch (NumberFormatException failure) {
                limit = 50;
            }
        }
        limit = Math.max(1, Math.min(limit, 500));
        e.response().json(200, playback.recent(userId, limit));
    }

    // ---------- 工具（MusicRatingEndpoints 同款最小重复：不触 MusicEndpoints 私有件） ----------

    private static JsonNode readBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            return JSON.createObjectNode();
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static String firstText(JsonNode node, String... keys) {
        for (String key : keys) {
            JsonNode v = node.get(key);
            if (v != null && !v.isNull() && !v.asText().isBlank()) {
                return v.asText();
            }
        }
        return null;
    }

    private static Long firstLong(JsonNode node, String... keys) {
        for (String key : keys) {
            JsonNode v = node.get(key);
            if (v != null && v.isNumber()) {
                return v.asLong();
            }
        }
        return null;
    }
}