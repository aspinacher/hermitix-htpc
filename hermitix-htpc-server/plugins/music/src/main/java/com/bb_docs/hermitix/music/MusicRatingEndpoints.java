package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackRatingMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.TrackRating;
import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;

/**
 * MUS-04 曲目评分端点（Should/P1/M4；契约盘点卷3 T-MUS-05 planned 承载）。
 *
 * <p>契约口径（需求文档定稿）：
 * <ul>
 *   <li>标度 0~5（T-MUS-05「PUT /api/music/tracks/{id}/rating（0~5）」）；0=未评分基线——
 *       GET 未评分恒回 rating=0（全函数，不 404），PUT rating=0=清除（删行，幂等）；
 *       表内 rating 闭集 1~5（用户级独立表 music_track_rating，V5）；</li>
 *   <li>用户级（「评分不跨 Profile 同步为当前接受口径」——契约盘点卷3 T-MUS-05；03 数据模型卷4C
 *       rating 客户端本地兜底列的服务端对偶承载）；(user_id, track_id) 唯一，重复 PUT 覆盖；</li>
 *   <li>权限对齐 music 口径：读=可见性（findByIdVisible）；写=曲目对请求者可见（非属主=不可见=404，
 *       music 契约表无 403）；写前可见性校验先于 body 解析（不泄露曲目存在性）；</li>
 *   <li>路由顺序纪律：/api/music/tracks/{id}/rating 静态段族先于 MusicEndpoints 注册
 *       （MusicPlugin.start 装配序；MusicLyricsEndpoints 同纪律；回归守护见 MusicRatingEndpointsTest）。</li>
 * </ul>
 */
final class MusicRatingEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();
    /** 评分上界（闭集 1~5 有效；0=未评分）。 */
    static final int RATING_MAX = 5;

    private MusicRatingEndpoints() {
    }

    static void register(Router router, MusicEndpoints.Ctx c) {
        Middleware guard = MusicGuard.guard(c.auth());
        router.get("/api/music/tracks/{id}/rating", guard, e -> getRating(e, c));
        router.put("/api/music/tracks/{id}/rating", guard, e -> putRating(e, c));
    }

    private static void getRating(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        TrackRating row = c.data().mapper(TrackRatingMapper.class).findByUserAndTrack(userId, id);
        e.response().json(200, view(id, row == null ? 0 : nz(row.getRating())));
    }

    private static void putRating(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        // 可见性先于 body 解析：非属主=不可见=404（不泄露曲目存在性，SEC-02 同口径）
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        int rating = parseRating(e);
        TrackRatingMapper mapper = c.data().mapper(TrackRatingMapper.class);
        if (rating == 0) {
            mapper.delete(userId, id); // 清除=删行（幂等：无行也 200）
        } else {
            TrackRating existing = mapper.findByUserAndTrack(userId, id);
            LocalDateTime now = LocalDateTime.now();
            if (existing == null) {
                TrackRating row = new TrackRating();
                row.setId(UUID.randomUUID().toString());
                row.setUserId(userId);
                row.setTrackId(id);
                row.setRating(rating);
                row.setCreatedAt(now);
                row.setUpdatedAt(now);
                mapper.insert(row);
            } else {
                mapper.updateRating(existing.getId(), rating, now);
            }
        }
        e.response().json(200, view(id, rating));
    }

    // ---------- 工具 ----------

    /** body {"rating": <int 0..5>}；数字或纯数字字符串皆收；缺字段/越界/非整数/坏 JSON → 400。 */
    private static int parseRating(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 JSON {\"rating\": 0-5}）");
        }
        JsonNode node;
        try {
            node = JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
        JsonNode value = node == null ? null : node.get("rating");
        if (value == null || value.isNull()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 rating 字段（整数 0-5）");
        }
        int rating;
        if (value.isNumber()) {
            if (!value.isIntegralNumber() || value.asDouble() != Math.rint(value.asDouble())) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "rating 必须为整数（0-5）");
            }
            rating = value.asInt();
        } else if (value.isTextual()) {
            try {
                rating = Integer.parseInt(value.asText().trim());
            } catch (NumberFormatException failure) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "rating 必须为整数（0-5）");
            }
        } else {
            throw new ApiException(ErrorCode.BAD_REQUEST, "rating 必须为整数（0-5）");
        }
        if (rating < 0 || rating > RATING_MAX) {
            throw new ApiException(ErrorCode.BAD_REQUEST,
                    "rating 越界: " + rating + "（闭集 0-5，0=清除）");
        }
        return rating;
    }

    private static Map<String, Object> view(String trackId, int rating) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("trackId", trackId);
        out.put("rating", rating);
        return out;
    }

    private static int nz(Integer v) {
        return v == null ? 0 : v;
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }
}
