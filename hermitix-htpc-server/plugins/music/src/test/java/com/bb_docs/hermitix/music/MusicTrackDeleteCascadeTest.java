package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.FavoriteMapper;
import com.bb_docs.hermitix.music.mapper.MusicPlayHistoryMapper;
import com.bb_docs.hermitix.music.mapper.TrackLyricMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.mapper.TrackRatingMapper;
import com.bb_docs.hermitix.music.mapper.TrackTagMapper;
import com.bb_docs.hermitix.music.model.MusicPlayHistory;
import com.bb_docs.hermitix.music.model.TrackLyric;
import com.bb_docs.hermitix.music.model.TrackRating;
import com.bb_docs.hermitix.music.model.TrackTag;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.music.service.MusicScanService;
import com.bb_docs.hermitix.music.service.MusicStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * audit-286 I1-1 修复守护：DELETE /api/music/tracks/{id} 级联补齐
 * music_favorite/music_track_rating/music_track_tag 三表
 * （此前仅歌词+播放历史，三表留孤儿行；曲目 ID 随机 UUID，孤儿行纯表膨胀）。
 *
 * <p>断言：删曲后五张随行表+曲目本体零残留；对照曲目（同专辑同批）不受误伤；
 * 同曲目他用户行一并清理（track_id 粒度而非属主粒度）；非属主 → 404 且不触发删除。
 * 真实 H2 迁移 + 生产 mapper XML（MusicTagEndpointsTest 同模式）。
 */
class MusicTrackDeleteCascadeTest {

    private MusicH2DataAccess data;
    private MusicTestRouter router;
    private String trackId;
    private String survivorId;
    /** 第292轮：purge 缝记录（deleteTrack 必须把曲目对象键交给 purge）。 */
    private final List<String> purgedKeys = new java.util.ArrayList<>();

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects(
                        "music/周杰伦/范特西/01 - 爱情悬崖.mp3",
                        "music/周杰伦/范特西/02 - 安静.mp3")).scan(null, "u1");
        trackId = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0).getId();
        survivorId = data.mapper(TrackMapper.class).search("安静", 10, 0).get(0).getId();
        seedCascadeRows("u1", trackId);
        seedCascadeRows("u2", trackId); // 同曲目他用户行：删曲后应一并清理（track_id 粒度）
        seedCascadeRows("u1", survivorId); // 对照曲目
        router = new MusicTestRouter();
        MusicEndpoints.register(router, ctx());
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private MusicEndpoints.Ctx ctx() {
        return new MusicEndpoints.Ctx(data, MusicConfig.empty(), new MusicStorage(MusicConfig.empty()),
                null, new MusicTestAuthService(), null, purgedKeys::add);
    }

    /** 五表随行关联行各一（收藏/评分/标签/歌词/播放历史）。 */
    private void seedCascadeRows(String userId, String track) {
        data.mapper(FavoriteMapper.class).insert(UUID.randomUUID().toString(), userId, track);
        TrackRating rating = new TrackRating();
        rating.setId(UUID.randomUUID().toString());
        rating.setUserId(userId);
        rating.setTrackId(track);
        rating.setRating(5);
        rating.setCreatedAt(LocalDateTime.now());
        rating.setUpdatedAt(LocalDateTime.now());
        data.mapper(TrackRatingMapper.class).insert(rating);
        TrackTag tag = new TrackTag();
        tag.setId(UUID.randomUUID().toString());
        tag.setUserId(userId);
        tag.setTrackId(track);
        tag.setTag("摇滚");
        tag.setCreatedAt(LocalDateTime.now());
        data.mapper(TrackTagMapper.class).insert(tag);
        TrackLyric lyric = new TrackLyric();
        lyric.setId(UUID.randomUUID().toString());
        lyric.setTrackId(track);
        lyric.setFormat("lrc");
        lyric.setContent("[00:01.00]词");
        lyric.setSource("test");
        lyric.setOffsetMs(0L); // offset_ms NOT NULL（V4）：显式 NULL 会绕过 DEFAULT，必须置 0
        lyric.setCreatedAt(LocalDateTime.now());
        lyric.setUpdatedAt(LocalDateTime.now());
        data.mapper(TrackLyricMapper.class).insert(lyric);
        MusicPlayHistory history = new MusicPlayHistory();
        history.setId(UUID.randomUUID().toString());
        history.setUserId(userId);
        history.setTrackId(track);
        history.setLastPlayedAt(LocalDateTime.now());
        data.mapper(MusicPlayHistoryMapper.class).insert(history);
    }

    @Test
    @DisplayName("属主删曲 → 200 {purged:true} + 对象随删；三表+歌词+播放历史+曲目本体零残留；对照曲目不受误伤")
    void deleteTrackCascadesAllCompanionTables() throws Exception {
        String objectKey = data.mapper(TrackMapper.class).findById(trackId).getObjectKey();
        MusicTestExchange ex = invoke("u1", trackId);
        MusicTestExchange.CapturedResponse resp = (MusicTestExchange.CapturedResponse) ex.response();
        assertEquals(200, resp.status(), "第292轮契约：200 + status/trackId/objectKey/purged");
        @SuppressWarnings("unchecked")
        java.util.Map<String, Object> body = (java.util.Map<String, Object>) resp.body();
        assertEquals("deleted", body.get("status"));
        assertEquals(Boolean.TRUE, body.get("purged"), "purge 成功披露");
        assertEquals(objectKey, body.get("objectKey"));
        assertTrue(purgedKeys.contains(objectKey), "曲目对象键必须交给 purge 缝");

        assertEquals(0, count("music_track", "id", trackId), "曲目本体已删");
        assertEquals(0, count("music_favorite", "track_id", trackId), "收藏零残留（含他用户行）");
        assertEquals(0, count("music_track_rating", "track_id", trackId), "评分零残留（含他用户行）");
        assertEquals(0, count("music_track_tag", "track_id", trackId), "标签零残留（含他用户行）");
        assertEquals(0, count("music_track_lyric", "track_id", trackId), "歌词零残留（既有级联回归）");
        assertEquals(0, count("music_play_history", "track_id", trackId), "播放历史零残留（既有级联回归）");

        // 对照曲目：五表行都在（级联只清目标曲目，不得误伤）
        assertEquals(1, count("music_favorite", "track_id", survivorId));
        assertEquals(1, count("music_track_rating", "track_id", survivorId));
        assertEquals(1, count("music_track_tag", "track_id", survivorId));
        assertEquals(1, count("music_track_lyric", "track_id", survivorId));
        assertEquals(1, count("music_play_history", "track_id", survivorId));
    }

    @Test
    @DisplayName("非属主删曲 → 404 且六项零删除（级联不得被越权触发）")
    void deleteTrackByNonOwnerIs404AndKeepsRows() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("u2", trackId));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
        assertEquals(2, count("music_favorite", "track_id", trackId), "u1+u2 收藏行保持");
        assertEquals(2, count("music_track_rating", "track_id", trackId));
        assertEquals(2, count("music_track_tag", "track_id", trackId));
        assertEquals(2, count("music_track_lyric", "track_id", trackId));
        assertEquals(2, count("music_play_history", "track_id", trackId));
        assertEquals(1, count("music_track", "id", trackId));
    }

    private MusicTestExchange invoke(String userId, String id) throws Exception {
        MusicTestRouter.Route route = router.route("DELETE", "/api/music/tracks/{id}");
        assertNotNull(route, "路由必须注册: DELETE /api/music/tracks/{id}");
        MusicTestExchange exchange = new MusicTestExchange("DELETE", "/api/music/tracks/" + id,
                Map.of("id", id), null, (String) null);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    /** 原生 JDBC 行数（零残留断言；表/列名为测试常量，非用户输入）。 */
    private int count(String table, String column, String value) throws Exception {
        try (Connection conn = data.dataSource().getConnection();
             PreparedStatement ps = conn.prepareStatement(
                     "SELECT COUNT(*) FROM " + table + " WHERE " + column + " = ?")) {
            ps.setString(1, value);
            try (ResultSet rs = ps.executeQuery()) {
                rs.next();
                return rs.getInt(1);
            }
        }
    }
}
