package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * 播放器功能点端点测试夹具：H2（真实 Flyway V1~V12 + 真实 mapper XML）+ 内存存储替身 + 测试路由表。
 *
 * <p>Ctx 只填端点用到的槽位（data/cfg/storage/auth），其余服务槽位置 null——
 * 新端点类不触碰扫描/转码/海报等服务，注册期只存 lambda 不会解引用。
 */
final class MediaPlayerTestFixture implements AutoCloseable {

    private static final ObjectMapper JSON = new ObjectMapper();

    final MediaH2DataAccess data;
    final InMemoryMediaStorage storage;
    final MediaTestAuthService auth;
    final MediaEndpoints.Ctx ctx;
    final MediaTestRouter router;

    private MediaPlayerTestFixture() {
        this.data = MediaH2DataAccess.start();
        this.data.registerMappers(MediaMappers.all());
        this.data.assertMappersRegistered(MediaMappers.all());
        this.data.migrate(List.of(MediaH2DataAccess.MIGRATION_LOCATION), MediaH2DataAccess.HISTORY_TABLE);
        this.storage = new InMemoryMediaStorage();
        this.auth = new MediaTestAuthService();
        this.ctx = new MediaEndpoints.Ctx(data, MediaPluginConfig.empty(), storage, null, null, null, null, null, auth, null, null, null);
        this.router = new MediaTestRouter();
        MediaPlayerFeatures.register(router, ctx);
    }

    static MediaPlayerTestFixture start() {
        return new MediaPlayerTestFixture();
    }

    /** 造一条媒体条目（duration 可空=未探测形态）。 */
    String seedItem(String id, String userId, Integer duration) {
        MediaItem item = new MediaItem();
        item.setId(id);
        item.setUserId(userId);
        item.setObjectKey("videos/" + id + ".mp4");
        item.setDuration(duration);
        data.mapper(MediaItemMapper.class).insert(item);
        return id;
    }

    MediaTestExchange exchange(String method, String path, Map<String, String> pathVars, String query, String bodyJson) {
        return new MediaTestExchange(method, path, pathVars, query, bodyJson);
    }

    void dispatch(MediaTestExchange exchange) throws Exception {
        router.dispatch(exchange);
    }

    static Principal principal(String userId) {
        return new Principal(userId, userId, Set.of(), Set.of(), "dev-test");
    }

    static Principal admin(String userId) {
        return new Principal(userId, userId, Set.of("admin"), Set.of(), "dev-test");
    }

    /** 解析捕获的 JSON 响应体。 */
    JsonNode json(MediaTestExchange exchange) throws Exception {
        return JSON.readTree(exchange.captured().bodyBytes());
    }

    @Override
    public void close() {
        data.close();
    }
}
