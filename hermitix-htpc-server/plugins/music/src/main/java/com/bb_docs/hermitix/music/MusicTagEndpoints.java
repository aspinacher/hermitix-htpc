package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.mapper.TrackTagMapper;
import com.bb_docs.hermitix.music.model.TrackTag;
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
 * MUS-04 曲目标签端点（Should/P1/M4；契约盘点卷3 T-MUS-05 planned 承载：POST/DELETE /api/music/tracks/{id}/tags）。
 *
 * <p>契约口径（契约盘点卷3 T-MUS-05 + 基线快照 MUS-G08）：
 * <ul>
 *   <li>端点形态=planned 行「POST/DELETE /api/music/tracks/{id}/tags」原样落地（集合路径，DELETE 以 ?tag= 定位；
 *       契约未定义读面——GET 标签列表/Track.tags 字段均不在 planned 口径，最小实现不含读面，读面缺口已回报待后续批裁决）；</li>
 *   <li>用户级自由命名标注（music_track_tag 单表，V6）：对齐 music_favorite/music_track_rating per-user 模型与
 *       「评分不跨 Profile 同步为当前接受口径」；不取 games 域 tags/game_tags 双表族（那是 hermitix_lobby 同步协议
 *       驱动，version/deleted 列属同步实体，music 无标签同步义务）；tag 名 VARCHAR(64) 对齐 vision_tag/lobby tags 口径；</li>
 *   <li>权限对齐 music 口径：写=曲目对请求者可见（findByIdVisible；非属主=不可见=404，music 契约表无 403）；
 *       写前可见性校验先于 body 解析（不泄露曲目存在性，MusicRatingEndpoints 同口径）；标签行落请求者 user_id；</li>
 *   <li>幂等：(user_id, track_id, tag) 唯一键——重复 POST 不落新行恒 200；DELETE 无行亦 204（removeFavorite 同语义）；</li>
 *   <li>路由顺序纪律：/api/music/tracks/{id}/tags 静态段族先于 MusicEndpoints 注册（MusicPlugin.start 装配序；
 *       歌词/评分族同纪律；回归守护见 MusicTagEndpointsTest.pluginOrderKeepsRoutesIntact）。</li>
 * </ul>
 */
final class MusicTagEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();
    /** 标签名长度上限（对齐 vision_tag.name/lobby tags.name VARCHAR(64) 口径）。 */
    static final int TAG_MAX = 64;

    private MusicTagEndpoints() {
    }

    static void register(Router router, MusicEndpoints.Ctx c) {
        Middleware guard = MusicGuard.guard(c.auth());
        router.post("/api/music/tracks/{id}/tags", guard, e -> addTag(e, c));
        router.delete("/api/music/tracks/{id}/tags", guard, e -> removeTag(e, c));
    }

    private static void addTag(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        // 可见性先于 body 解析：非属主=不可见=404（不泄露曲目存在性，SEC-02/MusicRatingEndpoints 同口径）
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        String tag = parseTag(e);
        TrackTagMapper mapper = c.data().mapper(TrackTagMapper.class);
        if (mapper.findByUserAndTrackAndTag(userId, id, tag) == null) {
            TrackTag row = new TrackTag();
            row.setId(UUID.randomUUID().toString());
            row.setUserId(userId);
            row.setTrackId(id);
            row.setTag(tag);
            row.setCreatedAt(LocalDateTime.now());
            mapper.insert(row);
        } // 已存在=幂等 200，不落新行（唯一键兜底）
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("trackId", id);
        out.put("tag", tag);
        e.response().json(200, out);
    }

    private static void removeTag(HttpExchange e, MusicEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        if (c.data().mapper(TrackMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        String raw = e.request().queryParams().get("tag");
        requireNonBlank(raw, "tag（query 参数）");
        String tag = raw.trim();
        if (tag.length() > TAG_MAX) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "tag 超长: " + tag.length() + "（上限 " + TAG_MAX + "）");
        }
        c.data().mapper(TrackTagMapper.class).delete(userId, id, tag);
        e.response().noContent();
    }

    // ---------- 工具 ----------

    /** body {"tag": "<name>"}；仅收字符串节点，trim 后非空且 ≤64；缺字段/空串/超长/非字符串/坏 JSON → 400。 */
    private static String parseTag(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 JSON {\"tag\": \"标签名\"}）");
        }
        JsonNode node;
        try {
            node = JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
        JsonNode value = node == null ? null : node.get("tag");
        if (value == null || value.isNull()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 tag 字段（字符串，上限 " + TAG_MAX + " 字符）");
        }
        if (!value.isTextual()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "tag 必须为字符串（上限 " + TAG_MAX + " 字符）");
        }
        String tag = value.asText().trim();
        if (tag.isEmpty()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "tag 不能为空");
        }
        if (tag.length() > TAG_MAX) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "tag 超长: " + tag.length() + "（上限 " + TAG_MAX + "）");
        }
        return tag;
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }
}
