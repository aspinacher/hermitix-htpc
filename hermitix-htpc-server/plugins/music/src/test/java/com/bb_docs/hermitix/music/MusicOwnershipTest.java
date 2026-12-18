package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.AlbumMapper;
import com.bb_docs.hermitix.music.mapper.FavoriteMapper;
import com.bb_docs.hermitix.music.mapper.PlaylistMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.Album;
import com.bb_docs.hermitix.music.model.Playlist;
import com.bb_docs.hermitix.music.model.Track;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.music.service.MusicScanService;
import com.bb_docs.hermitix.music.service.MusicStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * SEC-02/SEC-03：曲目级属主隔离（真实 H2 + 端点 handler）。
 * 艺术家/专辑表无 user_id（按名全局复用），可见性一律经 music_track.user_id 的 EXISTS 推导；
 * 歌单删/加/删曲写前校验 playlist 归属；非属主按 music 域口径=不可见=404（契约表无 403）。
 */
class MusicOwnershipTest {

    private MusicH2DataAccess data;
    private MusicTestRouter router;
    private String trackId;
    private String albumId;
    private String artistId;
    private String foreignTrackId;
    private String foreignAlbumId;
    private String foreignArtistId;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        // 双用户各走真实扫描路径：u1=周杰伦/范特西，u2=孙燕姿/我要的幸福
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/周杰伦/范特西/01 - 爱情悬崖.mp3")).scan(null, "u1");
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/孙燕姿/我要的幸福/01 - 开始懂了.mp3")).scan(null, "u2");
        Track own = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0);
        Track foreign = data.mapper(TrackMapper.class).search("开始懂了", 10, 0).get(0);
        trackId = own.getId();
        albumId = own.getAlbumId();
        artistId = data.mapper(AlbumMapper.class).findById(albumId).getArtistId();
        foreignTrackId = foreign.getId();
        foreignAlbumId = foreign.getAlbumId();
        foreignArtistId = data.mapper(AlbumMapper.class).findById(foreignAlbumId).getArtistId();
        router = new MusicTestRouter();
        // 真实 MusicStorage：presign 为本地签名，bucket 探测失败仅告警（本机 9000 未监听）
        MusicEndpoints.register(router, new MusicEndpoints.Ctx(
                data, MusicConfig.empty(), new MusicStorage(MusicConfig.empty()), null, new MusicTestAuthService(), null,
                key -> {
                }));
    }

    @Test
    @DisplayName("SEC-02：浏览/检索按曲目归属推导可见性（u2 看不到 u1 的艺术家/专辑/曲目）")
    void browseIsolatedByTrackOwnership() throws Exception {
        // u1：自己的内容全链可见
        assertEquals(1, listSize("GET", "/api/music/artists", null, null, "u1"), "u1 艺术家");
        assertEquals(1, listSize("GET", "/api/music/artists/{id}/albums", Map.of("id", artistId), null, "u1"), "u1 艺术家下专辑");
        assertEquals(1, listSize("GET", "/api/music/albums/{id}/tracks", Map.of("id", albumId), null, "u1"), "u1 专辑下曲目");
        assertEquals(1, trackItems("u1", null), "u1 曲目检索（无 q）");
        assertEquals(1, trackItems("u1", "爱情悬崖"), "u1 曲目检索（q）");
        // u2：看不到 u1 的任何内容（艺术家/专辑/曲目均只剩自己扫描的那份，见下方 =1 断言）
        assertEquals(0, listSize("GET", "/api/music/artists/{id}/albums", Map.of("id", artistId), null, "u2"), "u2 看 u1 艺术家=空");
        assertEquals(0, listSize("GET", "/api/music/albums/{id}/tracks", Map.of("id", albumId), null, "u2"), "u2 看 u1 专辑曲目=空");
        assertEquals(1, trackItems("u2", null), "u2 曲目检索（无 q）只见自己那条");
        assertEquals(0, trackItems("u2", "爱情悬崖"), "u2 检索 u1 曲名=空");
        // u2 只能看到自己的内容
        assertEquals(1, trackItems("u2", "开始懂了"), "u2 检索自己曲名");
        assertEquals(1, listSize("GET", "/api/music/artists", null, null, "u2"), "u2 艺术家（含自己扫描的孙燕姿）");
        assertEquals(1, listSize("GET", "/api/music/artists/{id}/albums", Map.of("id", foreignArtistId), null, "u2"), "u2 自己艺术家下专辑");
        assertEquals(1, listSize("GET", "/api/music/albums/{id}/tracks", Map.of("id", foreignAlbumId), null, "u2"), "u2 自己专辑下曲目");
    }

    @Test
    @DisplayName("SEC-02：stream 非属主曲目 404（不可见=不存在），属主仍得 presign JSON")
    void streamRejectsForeignTrack() throws Exception {
        ApiException failure = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/track/{id}/stream", Map.of("id", trackId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());

        MusicTestExchange owner = invoke("GET", "/api/music/track/{id}/stream", Map.of("id", trackId), null, null, "u1");
        MusicTestExchange.CapturedResponse ok = (MusicTestExchange.CapturedResponse) owner.response();
        assertEquals(200, ok.status());
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) ok.body();
        assertEquals(trackId, body.get("trackId"));
        assertNotNull(body.get("url"));
        assertNotNull(body.get("expiresInSeconds"));
    }

    @Test
    @DisplayName("SEC-02：音频代理 /audio 非属主曲目 404（与 /stream 同可见性口径）")
    void audioProxyRejectsForeignTrack() throws Exception {
        ApiException failure = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/track/{id}/audio", Map.of("id", trackId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
        // 路由注册与属主放行：u1 已过可见性关（单测环境无 S3 监听，止步于存储探测 EXTERNAL 而非 NOT_FOUND）
        try {
            invoke("GET", "/api/music/track/{id}/audio", Map.of("id", trackId), null, null, "u1");
        } catch (ApiException ownerEx) {
            assertNotEquals(ErrorCode.NOT_FOUND, ownerEx.code(), "属主不得 404（可见性已通过）");
        }
    }

    @Test
    @DisplayName("SEC-02：收藏他人曲目 404 且不落库，属主收藏成功")
    void addFavoriteRejectsForeignTrack() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("POST", "/api/music/favorites",
                Map.of(), null, "{\"trackId\":\"" + trackId + "\"}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
        assertEquals(0, data.mapper(FavoriteMapper.class).listByUser("u2").size(), "不得为不可见曲目落收藏");

        MusicTestExchange owner = invoke("POST", "/api/music/favorites",
                Map.of(), null, "{\"trackId\":\"" + trackId + "\"}", "u1");
        MusicTestExchange.CapturedResponse ok = (MusicTestExchange.CapturedResponse) owner.response();
        assertEquals(200, ok.status());
        assertEquals(1, data.mapper(FavoriteMapper.class).listByUser("u1").size());
    }

    @Test
    @DisplayName("SEC-03：歌单删/加/删曲对非属主 404 且数据不受损")
    void playlistWritesRejectNonOwner() throws Exception {
        String playlistId = createPlaylist("u1", "家庭歌单");

        ApiException del = assertThrows(ApiException.class, () -> invoke("DELETE", "/api/music/playlists/{id}",
                Map.of("id", playlistId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, del.code());
        assertNotNull(data.mapper(PlaylistMapper.class).findById(playlistId), "非属主删除后歌单必须存活");

        ApiException add = assertThrows(ApiException.class, () -> invoke("POST", "/api/music/playlists/{id}/tracks",
                Map.of("id", playlistId), null, "{\"trackId\":\"" + trackId + "\"}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, add.code());

        ApiException rm = assertThrows(ApiException.class, () -> invoke("DELETE", "/api/music/playlists/{id}/tracks/{trackId}",
                Map.of("id", playlistId, "trackId", trackId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, rm.code());
        assertEquals(0, data.mapper(PlaylistMapper.class).listTracks(playlistId).size(), "非属主操作不得改动歌单内容");
    }

    @Test
    @DisplayName("SEC-02+03：属主加曲须曲目可见；同曲目可重复入队（D-MUS-03）；属主删除 204")
    void ownerPlaylistFlowRequiresVisibleTrack() throws Exception {
        String playlistId = createPlaylist("u1", "我的歌单");

        ApiException foreign = assertThrows(ApiException.class, () -> invoke("POST", "/api/music/playlists/{id}/tracks",
                Map.of("id", playlistId), null, "{\"trackId\":\"" + foreignTrackId + "\"}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "不得把他人曲目加入自己的歌单");
        assertEquals(0, data.mapper(PlaylistMapper.class).listTracks(playlistId).size());

        MusicTestExchange first = invoke("POST", "/api/music/playlists/{id}/tracks",
                Map.of("id", playlistId), null, "{\"trackId\":\"" + trackId + "\"}", "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) first.response()).status());
        // D-MUS-03：重复入队不拒绝，位置递增
        MusicTestExchange second = invoke("POST", "/api/music/playlists/{id}/tracks",
                Map.of("id", playlistId), null, "{\"trackId\":\"" + trackId + "\"}", "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) second.response()).status());
        assertEquals(2, data.mapper(PlaylistMapper.class).listTracks(playlistId).size(), "同曲目两行均保留");
        assertEquals(2, data.mapper(PlaylistMapper.class).listTracks(playlistId).get(1).getPlaylistPosition());

        MusicTestExchange gone = invoke("DELETE", "/api/music/playlists/{id}", Map.of("id", playlistId), null, null, "u1");
        assertEquals(204, ((MusicTestExchange.CapturedResponse) gone.response()).status());
        assertNull(data.mapper(PlaylistMapper.class).findById(playlistId));
    }

    // ---------- 工具 ----------

    private MusicTestExchange invoke(String method, String path, Map<String, String> pathVars,
                                     String query, String body, String userId) throws Exception {
        MusicTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        MusicTestExchange exchange = new MusicTestExchange(method, path, pathVars, query, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private int listSize(String method, String path, Map<String, String> pathVars, String query, String userId) throws Exception {
        MusicTestExchange e = invoke(method, path, pathVars, query, null, userId);
        MusicTestExchange.CapturedResponse r = (MusicTestExchange.CapturedResponse) e.response();
        assertEquals(200, r.status());
        return ((List<?>) r.body()).size();
    }

    private int trackItems(String userId, String q) throws Exception {
        MusicTestExchange e = invoke("GET", "/api/music/tracks", Map.of(),
                q == null ? null : "q=" + java.net.URLEncoder.encode(q, java.nio.charset.StandardCharsets.UTF_8),
                null, userId);
        MusicTestExchange.CapturedResponse r = (MusicTestExchange.CapturedResponse) e.response();
        assertEquals(200, r.status());
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) r.body();
        return ((List<?>) body.get("items")).size();
    }

    private String createPlaylist(String userId, String name) throws Exception {
        MusicTestExchange e = invoke("POST", "/api/music/playlists", Map.of(), null,
                "{\"name\":\"" + name + "\"}", userId);
        MusicTestExchange.CapturedResponse r = (MusicTestExchange.CapturedResponse) e.response();
        assertEquals(200, r.status());
        return ((Playlist) r.body()).getId();
    }
    // ---------- 第252轮：删除曲目（审核暴露的缺口） ----------

    @Test
    @DisplayName("第252轮：属主可删自己的曲目；删后不可见（200 {purged} + 列表归零；第292轮契约升级）")
    void ownerCanDeleteOwnTrack() throws Exception {
        MusicTestExchange e = invoke("DELETE", "/api/music/tracks/{id}", Map.of("id", trackId), null, null, "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) e.response()).status(),
                "第292轮契约：删除成功 200 {status/trackId/objectKey/purged}");
        assertNull(data.mapper(TrackMapper.class).findById(trackId), "删除后 DB 必须查不到");
        assertEquals(0, trackItems("u1", "爱情悬崖"), "删后检索不到");
    }

    @Test
    @DisplayName("第252轮：不得删他人曲目（SEC-02：404 且行仍在）")
    void cannotDeleteForeignTrack() throws Exception {
        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/music/tracks/{id}", Map.of("id", trackId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "非属主=不可见=404");
        assertNotNull(data.mapper(TrackMapper.class).findById(trackId), "他人曲目不得被删");
    }

    @Test
    @DisplayName("第252轮：删不存在的 id 也走 404（不泄露存在性）")
    void deleteMissingTrackIsNotFound() throws Exception {
        ApiException missing = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/music/tracks/{id}", Map.of("id", "no-such-track"), null, null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code(), "不存在的曲目=404（不泄露存在性）");
    }
    // ---------- 第253轮：上传音乐文件（审核发现的出口缺口） ----------

    @Test
    @DisplayName("第253轮：上传端点已注册；参数校验先于存储访问（缺 filename/路径穿越均被拒）")
    void uploadEndpointValidatesBeforeStorage() {
        // 本测试环境无 S3（localhost:9000 未监听）→ 只验契约层：
        // 参数校验必须先生效，不能让请求带着坏路径打到存储。
        ApiException noName = assertThrows(ApiException.class, () -> invoke("POST", "/api/music/upload",
                Map.of(), "artist=x", "body", "u1"));
        assertEquals(ErrorCode.BAD_REQUEST, noName.code(), "缺 filename 必须 400");

        ApiException badArtist = assertThrows(ApiException.class, () -> invoke("POST", "/api/music/upload",
                Map.of(), "filename=a.mp3&artist=../evil", "body", "u1"));
        assertEquals(ErrorCode.VALIDATION, badArtist.code(), "artist 带 .. 必须被拒");

        ApiException badAlbum = assertThrows(ApiException.class, () -> invoke("POST", "/api/music/upload",
                Map.of(), "filename=a.mp3&album=x/y", "body", "u1"));
        assertEquals(ErrorCode.VALIDATION, badAlbum.code(), "album 带 / 必须被拒");

        // 合法参数 + 空 body → 400（校验链完整）
        ApiException empty = assertThrows(ApiException.class, () -> invoke("POST", "/api/music/upload",
                Map.of(), "filename=a.mp3", null, "u1"));
        assertEquals(ErrorCode.BAD_REQUEST, empty.code(), "空 body 必须 400");

        // 合法参数 + 非空 body → 命中存储（无 S3 时抛 IllegalStateException，端点应转明确错误而非 500 崩溃）
        RuntimeException storage = assertThrows(RuntimeException.class, () -> invoke("POST", "/api/music/upload",
                Map.of(), "filename=a.mp3", "ID3-sample", "u1"));
        assertTrue(storage instanceof ApiException,
                "存储不可用时端点应转 ApiException(EXTERNAL)，不得默默成功");
        assertEquals(ErrorCode.EXTERNAL, ((ApiException) storage).code(),
                "存储不可用必须是 EXTERNAL 明确错误");
    }
}
