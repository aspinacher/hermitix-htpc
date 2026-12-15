package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackLyricMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.TrackLyric;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicScanService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.sql.Connection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * MUS-15 sidecar 歌词捡取：扫描把同目录同名 .lrc 捡入 music_track_lyric（source=sidecar）。
 * 内存 KeyLister + SidecarReader 替身驱动（不连 S3）；旧构造（无 sidecar 缝）行为不受影响——既有测试零改动。
 */
class MusicScanServiceLyricsTest {

    private static final String AUDIO =
            "music/周杰伦/范特西/01 - 爱情悬崖.mp3";
    private static final String LRC_KEY =
            "music/周杰伦/范特西/01 - 爱情悬崖.lrc";

    private MusicH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
    }

    private MusicScanService scanWith(Map<String, byte[]> sidecars, String... keys) {
        return new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects(keys),
                key -> sidecars.get(key));
    }

    private String trackIdOf(String objectKey) {
        return data.mapper(TrackMapper.class).findByKeys(List.of(objectKey)).get(0).getId();
    }

    @Test
    @DisplayName("首扫捡取 sidecar：歌词行落库（source=sidecar、format=lrc），matched .lrc 不计 skipped")
    void sidecarAttachedOnFirstScan() {
        MusicScanService scan = scanWith(
                Map.of(LRC_KEY, "[00:01.00]词\n".getBytes(StandardCharsets.UTF_8)),
                AUDIO, LRC_KEY, "music/周杰伦/范特西/cover.jpg");
        MusicScanService.Result r = scan.scan(null, "u1");
        assertEquals(1, r.added());
        assertEquals(1, r.lyrics(), "sidecar 歌词挂载 1 条");
        assertEquals(1, r.skipped(), "仅 cover.jpg 计 skipped（matched .lrc 不计）");

        TrackLyric lyric = data.mapper(TrackLyricMapper.class).findByTrackId(trackIdOf(AUDIO));
        assertNotNull(lyric);
        assertEquals("lrc", lyric.getFormat());
        assertEquals("sidecar", lyric.getSource());
        assertEquals("[00:01.00]词\n", lyric.getContent());
        assertEquals(Long.valueOf(0L), lyric.getOffsetMs());
    }

    @Test
    @DisplayName("重扫幂等且不覆盖 manual 歌词（内容/source 保持用户版本）")
    void rescanDoesNotOverwriteManual() throws Exception {
        Map<String, byte[]> sidecars = Map.of(LRC_KEY, "[00:01.00]sidecar词\n".getBytes(StandardCharsets.UTF_8));
        scanWith(sidecars, AUDIO, LRC_KEY).scan(null, "u1");
        // 模拟用户手动改写（直连 H2 改内容/来源）
        try (Connection conn = data.dataSource().getConnection();
             var ps = conn.prepareStatement("UPDATE music_track_lyric SET content = ?, source = ?")) {
            ps.setString(1, "手动版");
            ps.setString(2, "manual");
            ps.executeUpdate();
        }
        MusicScanService.Result r2 = scanWith(sidecars, AUDIO, LRC_KEY).scan(null, "u1");
        assertEquals(0, r2.added());
        assertEquals(0, r2.lyrics(), "已有歌词行即跳过（重扫幂等）");
        TrackLyric lyric = data.mapper(TrackLyricMapper.class).findByTrackId(trackIdOf(AUDIO));
        assertEquals("手动版", lyric.getContent(), "sidecar 重扫不得覆盖 manual 歌词");
        assertEquals("manual", lyric.getSource());
    }

    @Test
    @DisplayName("非法 sidecar（无时间轴）与坏编码：仅告警跳过，曲目照常入库")
    void invalidSidecarSkippedTrackStillInserted() {
        String audio2 = "music/周杰伦/范特西/02 - 半岛铁盒.mp3";
        String badEncodingKey = "music/周杰伦/范特西/02 - 半岛铁盒.lrc";
        Map<String, byte[]> sidecars = new HashMap<>();
        sidecars.put(LRC_KEY, "无时间轴纯文本".getBytes(StandardCharsets.UTF_8));
        sidecars.put(badEncodingKey, new byte[]{(byte) 0xC3, (byte) 0x28, (byte) 0xFF});
        MusicScanService scan = scanWith(sidecars, AUDIO, LRC_KEY, audio2, badEncodingKey);
        MusicScanService.Result r = scan.scan(null, "u1");
        assertEquals(2, r.added(), "两首曲目照常入库");
        assertEquals(0, r.lyrics(), "非法 sidecar 一律不挂");
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackIdOf(AUDIO)));
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackIdOf(audio2)));
    }

    @Test
    @DisplayName("孤儿 .lrc（无对应音频）不入库；大写 .LRC 正常匹配")
    void orphanIgnoredAndUppercaseMatched() {
        String upperLrc = "music/周杰伦/范特西/01 - 爱情悬崖.LRC";
        String orphanLrc = "music/周杰伦/范特西/03 - 孤儿.lrc";
        Map<String, byte[]> sidecars = new HashMap<>();
        sidecars.put(upperLrc, "[00:01.00]大写匹配\n".getBytes(StandardCharsets.UTF_8));
        sidecars.put(orphanLrc, "[00:01.00]孤儿\n".getBytes(StandardCharsets.UTF_8));
        MusicScanService scan = scanWith(sidecars, AUDIO, upperLrc, orphanLrc);
        MusicScanService.Result r = scan.scan(null, "u1");
        assertEquals(1, r.added());
        assertEquals(1, r.lyrics(), "仅匹配音频的 .LRC 入库");
        assertEquals(1, r.skipped(), "孤儿 .lrc 计 skipped（非音频且未消费）");
        TrackLyric lyric = data.mapper(TrackLyricMapper.class).findByTrackId(trackIdOf(AUDIO));
        assertEquals("[00:01.00]大写匹配\n", lyric.getContent(), "content 为 LRC 原文（解析在 GET 响应层）");
    }

    @Test
    @DisplayName("sidecar 读取抛异常（存储 degraded）→ 降级跳过，不阻断扫描")
    void readerFailureDegradesGracefully() {
        MusicScanService scan = new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects(AUDIO, LRC_KEY),
                key -> {
                    throw new IllegalStateException("对象存储不可用（degraded 模式）");
                });
        MusicScanService.Result r = scan.scan(null, "u1");
        assertEquals(1, r.added(), "曲目照常入库");
        assertEquals(0, r.lyrics());
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackIdOf(AUDIO)));
    }
}