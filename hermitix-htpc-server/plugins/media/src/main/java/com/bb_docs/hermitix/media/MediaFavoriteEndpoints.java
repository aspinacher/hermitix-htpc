package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaFavoriteMapper;
import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.net.MediaReply;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;

/**
 * MED-05 收藏（media 条目收藏）：契约形态与 music-plugin /api/music/favorites 对齐，响应走 media 平铺信封。
 *
 * <p>**注册顺序硬约束**：本组路由必须在 {@link MediaEndpoints#register} 之前注册——
 * GET /api/media/favorites 若晚于 /api/media/{id} 注册会被其吞掉（宿主路由 first-match-wins，
 * 见 RouterImpl.invokeRoute；同机制先例：/api/transcode/profiles 先于 /api/transcode/{taskId}）。
 */
final class MediaFavoriteEndpoints {

    private MediaFavoriteEndpoints() {
    }

    static void register(Router router, MediaEndpoints.Ctx c) {
        Middleware guard = AuthFlow.guard(c.auth());
        router.get("/api/media/favorites", guard, e -> list(e, c));
        router.post("/api/media/favorites", guard, e -> add(e, c));
        router.delete("/api/media/favorites/{itemId}", guard, e -> remove(e, c));
    }

    /** 收藏列表（media_item 全字段 + favorite_time；收藏时间降序）。 */
    private static void list(HttpExchange e, MediaEndpoints.Ctx c) {
        MediaReply.json(e.response(), c.data().mapper(MediaFavoriteMapper.class)
                .listByUser(PlayerSupport.userId(e, c.auth())));
    }

    /** 收藏条目（幂等：已收藏不重复插入；条目不存在 404）。 */
    private static void add(HttpExchange e, MediaEndpoints.Ctx c) {
        Map<String, Object> body = PlayerSupport.readJson(e);
        String itemId = PlayerSupport.text(body.get("item_id"));
        if (itemId == null || itemId.isBlank()) {
            MediaReply.badRequest(e.response(), "item_id 必填");
            return;
        }
        if (c.data().mapper(MediaItemMapper.class).findById(itemId) == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        String userId = PlayerSupport.userId(e, c.auth());
        MediaFavoriteMapper mapper = c.data().mapper(MediaFavoriteMapper.class);
        if (mapper.countByUser(userId, itemId) == 0) {
            mapper.insert(UUID.randomUUID().toString(), userId, itemId);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("favorited", true);
        out.put("item_id", itemId);
        MediaReply.json(e.response(), out);
    }

    /** 取消收藏（幂等：未收藏也 204）。 */
    private static void remove(HttpExchange e, MediaEndpoints.Ctx c) {
        String itemId = e.request().pathVar("itemId");
        c.data().mapper(MediaFavoriteMapper.class).delete(PlayerSupport.userId(e, c.auth()), itemId);
        MediaReply.noContent(e.response());
    }
}