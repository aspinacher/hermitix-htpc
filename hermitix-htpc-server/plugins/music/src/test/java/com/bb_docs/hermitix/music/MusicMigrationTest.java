package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.MusicMappers;
import com.bb_docs.hermitix.music.mapper.TrackLyricMapper;
import com.bb_docs.hermitix.music.model.TrackLyric;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 迁移冒烟（对齐 MediaMigrationTest 模式）：V1~V8 必须在 H2（MODE=MySQL）上全部成功执行。
*
 * <p>重点：V4（MUS-15 曲目歌词表）/V5（MUS-04 曲目评分表）/V6（MUS-04 曲目标签表）/V7（COM-11 播放记录表）/
 * V8（媒体域批·歌词 1:N 唯一键 (track_id, lang)）history 里 success=true +
 * 表结构（列/唯一键）与读写实证；若 H2 不兼容，history 里就不会出现对应版本，
* 测试直接失败，而不是悄悄跳过。
 *
 * <p>注意：H2 MySQL 模式下 Flyway 的 history 表/列是带引号的小写标识符，查询时必须原样加双引号。
 */
class MusicMigrationTest {

    private MusicH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.registerMappers(MusicMappers.all());
        data.assertMappersRegistered(MusicMappers.all());
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("V1~V8 迁移全部在 H2 成功执行（含 MUS-15 歌词 V4 / MUS-04 评分 V5 / 标签 V6 / COM-11 播放记录 V7 / 歌词 1:N V8）")
    void allMigrationsAppliedIncludingTrackLyricsV4() throws Exception {
        List<String> versions = new ArrayList<>();
        String sql = "SELECT \"version\", \"success\" FROM \"" + MusicH2DataAccess.HISTORY_TABLE
                + "\" ORDER BY \"installed_rank\"";
        try (Connection connection = data.dataSource().getConnection();
             PreparedStatement statement = connection.prepareStatement(sql)) {
            try (ResultSet rs = statement.executeQuery()) {
                while (rs.next()) {
                    assertTrue(rs.getBoolean(2), "迁移必须执行成功: " + rs.getString(1));
                    String version = rs.getString(1);
                    if (version != null) {
                        // 基线行（baselineOnMigrate 产生）version 为 null，不计入迁移版本
                        versions.add(version);
                    }
                }
            }
        }
        assertEquals(List.of("1", "2", "3", "4", "5", "6", "7", "8"), versions,
                "V1~V8 must all run on H2 (schema V1, playlist-storage V2, playlist-password V3,"
                        + " track-lyrics V4, track-rating V5, track-tag V6, play-history V7, lyric-multi-lang V8)");
    }

    @Test
    @DisplayName("V5 表结构：music_track_rating 六列 + (user_id, track_id) 唯一键")
    void trackRatingTableStructureAndUniqueIndex() throws Exception {
        List<String> columns = new ArrayList<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getColumns(connection.getCatalog(), null,
                     "MUSIC_TRACK_RATING", null)) {
            while (rs.next()) {
                columns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
            }
        }
        assertTrue(columns.containsAll(List.of("ID", "USER_ID", "TRACK_ID", "RATING",
                        "CREATED_AT", "UPDATED_AT")),
                "music_track_rating 列缺失: " + columns);

        // (user_id, track_id) 复合唯一键（用户级评分一人一曲目一行；H2 复合索引逐列各出一行）
        Set<String> uniqueColumns = new HashSet<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getIndexInfo(connection.getCatalog(), null,
                     "MUSIC_TRACK_RATING", true, false)) {
            while (rs.next()) {
                if (!rs.getBoolean("NON_UNIQUE")) {
                    uniqueColumns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
                }
            }
        }
        assertTrue(uniqueColumns.containsAll(List.of("USER_ID", "TRACK_ID")),
                "(user_id, track_id) 唯一键必须存在: " + uniqueColumns);
    }

    @Test
    @DisplayName("V6 表结构：music_track_tag 五列 + (user_id, track_id, tag) 唯一键")
    void trackTagTableStructureAndUniqueIndex() throws Exception {
        List<String> columns = new ArrayList<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getColumns(connection.getCatalog(), null,
                     "MUSIC_TRACK_TAG", null)) {
            while (rs.next()) {
                columns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
            }
        }
        assertTrue(columns.containsAll(List.of("ID", "USER_ID", "TRACK_ID", "TAG", "CREATED_AT")),
                "music_track_tag 列缺失: " + columns);

        // (user_id, track_id, tag) 复合唯一键（用户级标签幂等去重；H2 复合索引逐列各出一行）
        Set<String> uniqueColumns = new HashSet<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getIndexInfo(connection.getCatalog(), null,
                     "MUSIC_TRACK_TAG", true, false)) {
            while (rs.next()) {
                if (!rs.getBoolean("NON_UNIQUE")) {
                    uniqueColumns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
                }
            }
        }
        assertTrue(uniqueColumns.containsAll(List.of("USER_ID", "TRACK_ID", "TAG")),
                "(user_id, track_id, tag) 唯一键必须存在: " + uniqueColumns);
    }

    @Test
    @DisplayName("V7 表结构：music_play_history 六列 + (user_id, track_id) 唯一键")
    void playHistoryTableStructureAndUniqueIndex() throws Exception {
        List<String> columns = new ArrayList<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getColumns(connection.getCatalog(), null,
                     "MUSIC_PLAY_HISTORY", null)) {
            while (rs.next()) {
                columns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
            }
        }
        assertTrue(columns.containsAll(List.of("ID", "USER_ID", "TRACK_ID", "POSITION_SECONDS",
                        "DURATION_SECONDS", "LAST_PLAYED_AT")),
                "music_play_history 列缺失: " + columns);

        // (user_id, track_id) 复合唯一键（用户级播放记录 upsert 去重；H2 复合索引逐列各出一行）
        Set<String> uniqueColumns = new HashSet<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getIndexInfo(connection.getCatalog(), null,
                     "MUSIC_PLAY_HISTORY", true, false)) {
            while (rs.next()) {
                if (!rs.getBoolean("NON_UNIQUE")) {
                    uniqueColumns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
                }
            }
        }
        assertTrue(uniqueColumns.containsAll(List.of("USER_ID", "TRACK_ID")),
                "(user_id, track_id) 唯一键必须存在: " + uniqueColumns);
    }

    @Test
    @DisplayName("V4+V8 表结构：music_track_lyric 九列 + (track_id, lang) 复合唯一键")
    void trackLyricTableStructureAndUniqueIndex() throws Exception {
        List<String> columns = new ArrayList<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getColumns(connection.getCatalog(), null,
                     "MUSIC_TRACK_LYRIC", null)) {
            while (rs.next()) {
                columns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
            }
        }
        assertTrue(columns.containsAll(List.of("ID", "TRACK_ID", "FORMAT", "CONTENT", "SOURCE",
                        "LANG", "OFFSET_MS", "CREATED_AT", "UPDATED_AT")),
                "music_track_lyric 列缺失: " + columns);

        // V8 复合唯一键（1:N 多版本：同曲目同语言一行；H2 复合索引逐列各出一行）
        Set<String> uniqueColumns = new HashSet<>();
        try (Connection connection = data.dataSource().getConnection();
             ResultSet rs = connection.getMetaData().getIndexInfo(connection.getCatalog(), null,
                     "MUSIC_TRACK_LYRIC", true, false)) {
            while (rs.next()) {
                if (!rs.getBoolean("NON_UNIQUE")) {
                    uniqueColumns.add(rs.getString("COLUMN_NAME").toUpperCase(Locale.ROOT));
                }
            }
        }
        assertTrue(uniqueColumns.containsAll(List.of("TRACK_ID", "LANG")),
                "(track_id, lang) 复合唯一键必须存在（V8）: " + uniqueColumns);
    }

    @Test
    @DisplayName("表读写实证：插入 → 读回（中文内容/负偏移）→ 更新 → 删除")
    void trackLyricRoundtrip() {
        TrackLyricMapper mapper = data.mapper(TrackLyricMapper.class);
        TrackLyric lyric = new TrackLyric();
        lyric.setId("lyr-roundtrip");
        lyric.setTrackId("track-roundtrip");
        lyric.setFormat("lrc");
        lyric.setContent("[ti:测试]\n[00:01.00]中文歌词\n第二行\n");
        lyric.setSource("manual");
        lyric.setLang("zh");
        lyric.setOffsetMs(-200L);
        LocalDateTime now = LocalDateTime.now();
        lyric.setCreatedAt(now);
        lyric.setUpdatedAt(now);
        assertEquals(1, mapper.insert(lyric));

        TrackLyric loaded = mapper.findByTrackId("track-roundtrip");
        assertNotNull(loaded);
        assertEquals("lrc", loaded.getFormat());
        assertEquals(lyric.getContent(), loaded.getContent(), "中文/换行内容必须原样往返");
        assertEquals("manual", loaded.getSource());
        assertEquals("zh", loaded.getLang());
        assertEquals(Long.valueOf(-200L), loaded.getOffsetMs());
        assertNotNull(loaded.getCreatedAt());
        assertNotNull(loaded.getUpdatedAt());

        loaded.setContent("[00:02.00]更新后");
        loaded.setOffsetMs(0L);
        loaded.setUpdatedAt(LocalDateTime.now());
        assertEquals(1, mapper.update(loaded));
        TrackLyric updated = mapper.findByTrackId("track-roundtrip");
        assertEquals("[00:02.00]更新后", updated.getContent());
        assertEquals(Long.valueOf(0L), updated.getOffsetMs());

        assertEquals(1, mapper.deleteByTrackId("track-roundtrip"));
        assertNull(mapper.findByTrackId("track-roundtrip"));
    }

    @Test
    @DisplayName("V8 唯一键约束真实生效：同 track_id 同 lang 第二次插入被拒；不同 lang 共存（1:N）")
    void trackLyricUniquePerTrackEnforced() {
        TrackLyricMapper mapper = data.mapper(TrackLyricMapper.class);
        TrackLyric first = new TrackLyric();
        first.setId("lyr-uniq-1");
        first.setTrackId("track-uniq");
        first.setFormat("plain");
        first.setContent("第一版");
        first.setSource("manual");
        first.setLang("en");
        first.setOffsetMs(0L);
        first.setCreatedAt(LocalDateTime.now());
        first.setUpdatedAt(LocalDateTime.now());
        mapper.insert(first);

        TrackLyric second = new TrackLyric();
        second.setId("lyr-uniq-2");
        second.setTrackId("track-uniq");
        second.setFormat("plain");
        second.setContent("第二版");
        second.setSource("manual");
        second.setLang("en");
        second.setOffsetMs(0L);
        second.setCreatedAt(LocalDateTime.now());
        second.setUpdatedAt(LocalDateTime.now());
        Exception violation = assertThrows(Exception.class, () -> mapper.insert(second));
        StringBuilder chain = new StringBuilder();
        for (Throwable root = violation; root != null; root = root.getCause()) {
            chain.append(root.getMessage()).append('\n');
        }
        assertTrue(chain.toString().toUpperCase(Locale.ROOT).contains("UK_MUSIC_TRACK_LYRIC")
                        || chain.toString().toLowerCase(Locale.ROOT).contains("unique"),
                "约束违例消息应指向唯一键: " + chain);
        assertNotNull(mapper.findByTrackId("track-uniq"), "第一版不得丢失");

        // 1:N 正例：同曲目不同语言版本共存（V8 后 DB 允许；原文行 NULL lang 的唯一性由端点层 upsert 保证）
        TrackLyric third = new TrackLyric();
        third.setId("lyr-uniq-3");
        third.setTrackId("track-uniq");
        third.setFormat("plain");
        third.setContent("译文版");
        third.setSource("manual");
        third.setLang("zh");
        third.setOffsetMs(0L);
        third.setCreatedAt(LocalDateTime.now());
        third.setUpdatedAt(LocalDateTime.now());
        assertEquals(1, mapper.insert(third), "不同 lang 版本应共存（1:N）");
        assertEquals(2, mapper.listByTrackId("track-uniq").size(), "两语言版本均可见");
    }
}
