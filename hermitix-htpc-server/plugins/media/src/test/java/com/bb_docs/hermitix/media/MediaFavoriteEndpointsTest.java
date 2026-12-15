package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaFavoriteMapper;
import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.model.MediaFavoriteItem;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** MED-05 收藏：mapper 语义 + 端点正反（404/400/幂等/按用户隔离）+ guard 401。 */
class MediaFavoriteEndpointsTest {

    private MediaPlayerTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = MediaPlayerTestFixture.start();
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    @Test
    @DisplayName("mapper：插入/查重/列表带条目字段与收藏时间/删除")
    void mapperLifecycle() {
        fx.seedItem("item-1", "u1", null);
        MediaFavoriteMapper fav = fx.data.mapper(MediaFavoriteMapper.class);
        fav.insert("f1", "u1", "item-1");
        assertEquals(1, fav.countByUser("u1", "item-1"));
        List<MediaFavoriteItem> list = fav.listByUser("u1");
        assertEquals(1, list.size());
        assertEquals("item-1", list.get(0).getId());
        assertEquals("videos/item-1.mp4", list.get(0).getObjectKey(), "列表须带条目全字段");
        assertNotNull(list.get(0).getFavoriteTime());
        fav.delete("u1", "item-1");
        assertEquals(0, fav.countByUser("u1", "item-1"));
        assertTrue(fav.listByUser("u1").isEmpty());
    }

    @Test
    @DisplayName("条目已删的孤儿收藏行不入列表（join 自然过滤）")
    void orphanFavoriteRowsExcluded() {
        fx.seedItem("item-1", "u1", null);
        MediaFavoriteMapper fav = fx.data.mapper(MediaFavoriteMapper.class);
        fav.insert("f1", "u1", "item-1");
        fx.data.mapper(MediaItemMapper.class).deleteById("item-1");
        assertTrue(fav.listByUser("u1").isEmpty(), "join 不得返回已删条目");
    }

    @Test
    @DisplayName("GET 列表：平铺数组含 favorite_time")
    void listEndpoint() throws Exception {
        fx.seedItem("item-1", "u1", null);
        fx.data.mapper(MediaFavoriteMapper.class).insert("f1", "u1", "item-1");
        MediaTestExchange ex = fx.exchange("GET", "/api/media/favorites", Map.of(), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(ex);
        assertEquals(200, ex.captured().status());
        JsonNode body = fx.json(ex);
        assertTrue(body.isArray());
        assertEquals(1, body.size());
        assertEquals("item-1", body.get(0).get("id").asText());
        // 实体经 Jackson 默认序列化（与 getMedia/listMedia 同口径）：字段 camelCase
        assertTrue(body.get(0).has("favoriteTime"), "收藏时间字段（camelCase 实体口径）");
    }

    @Test
    @DisplayName("POST 收藏：幂等；条目缺失 404；item_id 缺失 400")
    void addEndpoint() throws Exception {
        fx.seedItem("item-1", "u1", null);
        MediaTestExchange first = fx.exchange("POST", "/api/media/favorites", Map.of(), null,
                "{\"item_id\":\"item-1\"}").withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(first);
        assertEquals(200, first.captured().status());
        JsonNode body = fx.json(first);
        assertTrue(body.get("favorited").asBoolean());
        assertEquals("item-1", body.get("item_id").asText());

        MediaTestExchange second = fx.exchange("POST", "/api/media/favorites", Map.of(), null,
                "{\"item_id\":\"item-1\"}").withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(second);
        assertEquals(200, second.captured().status());
        assertEquals(1, fx.data.mapper(MediaFavoriteMapper.class).countByUser("u1", "item-1"),
                "重复收藏不得产生第二行");

        MediaTestExchange missing = fx.exchange("POST", "/api/media/favorites", Map.of(), null,
                "{\"item_id\":\"no-such-item\"}").withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(missing);
        assertEquals(404, missing.captured().status());
        assertEquals("not_found", fx.json(missing).get("code").asText());

        MediaTestExchange noId = fx.exchange("POST", "/api/media/favorites", Map.of(), null, "{}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(noId);
        assertEquals(400, noId.captured().status());
        assertEquals("bad_request", fx.json(noId).get("code").asText());
    }

    @Test
    @DisplayName("DELETE 取消：幂等（未收藏也 204）；收藏后取消清空")
    void removeEndpoint() throws Exception {
        MediaTestExchange noop = fx.exchange("DELETE", "/api/media/favorites/item-x", Map.of("itemId", "item-x"),
                null, null).withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(noop);
        assertEquals(204, noop.captured().status());

        fx.seedItem("item-1", "u1", null);
        fx.data.mapper(MediaFavoriteMapper.class).insert("f1", "u1", "item-1");
        MediaTestExchange remove = fx.exchange("DELETE", "/api/media/favorites/item-1", Map.of("itemId", "item-1"),
                null, null).withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(remove);
        assertEquals(204, remove.captured().status());
        assertEquals(0, fx.data.mapper(MediaFavoriteMapper.class).countByUser("u1", "item-1"));
    }

    @Test
    @DisplayName("收藏按用户隔离（u1 收藏不见于 u2 列表）")
    void favoritesArePerUser() throws Exception {
        fx.seedItem("item-1", "u1", null);
        fx.data.mapper(MediaFavoriteMapper.class).insert("f1", "u1", "item-1");
        MediaTestExchange ex = fx.exchange("GET", "/api/media/favorites", Map.of(), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u2"));
        fx.dispatch(ex);
        assertEquals(200, ex.captured().status());
        assertEquals(0, fx.json(ex).size());
    }

    @Test
    @DisplayName("guard：无凭据 401；?token= 有效凭据放行并绑定 Principal")
    void guardRejectsMissingCredentials() throws Exception {
        Middleware guard = AuthFlow.guard(new MediaTestAuthService());
        MediaTestExchange anon = fx.exchange("GET", "/api/media/favorites", Map.of(), null, null);
        // MiddlewareChain 是单参推进句柄：无凭据路径不得触达 proceed
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(anon, chain -> {
                    throw new IllegalStateException("无凭据不得放行");
                }));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());

        MediaTestExchange tokenized = fx.exchange("GET", "/api/media/favorites", Map.of(),
                "token=" + MediaTestAuthService.GOOD_TOKEN, null);
        final Principal[] bound = new Principal[1];
        // proceed 的入参即原 exchange（guard 已把 Principal 挂到 attr）
        guard.handle(tokenized, exchange -> bound[0] = exchange.attr(AuthFlow.PRINCIPAL_ATTR, Principal.class));
        assertNotNull(bound[0], "?token= 路径须绑定 Principal");
        assertEquals("u-token", bound[0].userId());
    }
}