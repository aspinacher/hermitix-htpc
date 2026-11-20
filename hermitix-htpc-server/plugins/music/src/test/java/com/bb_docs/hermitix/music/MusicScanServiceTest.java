package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.AlbumMapper;
import com.bb_docs.hermitix.music.mapper.ArtistMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.Album;
import com.bb_docs.hermitix.music.model.Artist;
import com.bb_docs.hermitix.music.model.Track;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicScanService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/** MU-1：库扫描——三级解析、幂等、刷新补齐、非音频跳过（内存 KeyLister，不连 S3）。 */
class MusicScanServiceTest {

    private MusicH2DataAccess data;
    private MusicScanService scan;

    /** 内存对象列举替身 */
    static List<S3Object> objects(String... keys) {
        List<S3Object> out = new ArrayList<>();
        for (String k : keys) {
            out.add(S3Object.builder().key(k).size(1024L).build());
        }
        return out;
    }

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        scan = new MusicScanService(MusicConfig.empty(), data, (prefix, limit) -> objects(
                "music/周杰伦/范特西/01 - 爱情悬崖.mp3",
                "music/周杰伦/范特西/02 - 半岛铁盒.mp3",
                "music/other/cover.jpg",
                "lonely-file.flac"
        ));
    }

    @Test
    @DisplayName("首扫：artist/album/track 三级入库，track_no 与 title 解析正确")
    void firstScanBuildsHierarchy() {
        MusicScanService.Result r = scan.scan(null, "u1");
        assertEquals(3, r.added(), "2 首范特西曲目 + 1 首层级不足曲目 = 3 入库");
        assertEquals(1, r.skipped(), "仅 cover.jpg 非音频跳过");

        List<Artist> artists = data.mapper(ArtistMapper.class).findAll();
        assertEquals(2, artists.size(), "周杰伦 + 未知艺术家（lonely-file.flac 层级不足）");
        Artist artist = data.mapper(ArtistMapper.class).findByName("周杰伦");
        assertNotNull(artist);
        List<Album> albums = data.mapper(AlbumMapper.class).findByArtist(artist.getId());
        assertEquals(1, albums.size());
        Album album = albums.get(0);
        assertEquals("范特西", album.getName());

        List<Track> tracks = data.mapper(TrackMapper.class).findByAlbum(album.getId());
        assertEquals(2, tracks.size());
        Track first = tracks.get(0);
        assertEquals(1, first.getTrackNo());
        assertEquals("爱情悬崖", first.getTitle());
        assertEquals("mp3", first.getFormat());
        assertEquals("周杰伦", first.getArtistName());
        assertEquals("范特西", first.getAlbumName());
    }

    @Test
    @DisplayName("重复扫描幂等：added/refreshed 归零")
    void repeatedScanIsIdempotent() {
        scan.scan(null, "u1");
        MusicScanService.Result r2 = scan.scan(null, "u1");
        assertEquals(0, r2.added());
        assertEquals(0, r2.refreshed());
        assertEquals(3, data.mapper(TrackMapper.class).count());
    }

    @Test
    @DisplayName("层级不足回落未知艺术家/未知专辑；非音频跳过计数")
    void shallowKeysFallBackToUnknown() {
        scan.scan(null, "u1");
        Artist unknown = data.mapper(ArtistMapper.class).findByName("未知艺术家");
        assertNotNull(unknown, "lonely-file.flac 应落未知艺术家");
        List<Album> albums = data.mapper(AlbumMapper.class).findByArtist(unknown.getId());
        assertEquals(1, albums.size());
        assertEquals("未知专辑", albums.get(0).getName());
    }

    @Test
    @DisplayName("刷新：既有曲目缺 title/归属时重扫补齐")
    void rescanFillsMissingFields() throws Exception {
        scan.scan(null, "u1");
        scan.scan(null, "u1");
        final String KEY = "music/周杰伦/范特西/02 - 半岛铁盒.mp3";
        // 前置：直连 H2 清空 title 与归属（refresh 是 COALESCE 补齐语义，不能反向清空）
        try (var conn = data.dataSource().getConnection();
             var ps = conn.prepareStatement("UPDATE music_track SET title = NULL, album_id = NULL WHERE object_key = ?")) {
            ps.setString(1, "music/周杰伦/范特西/02 - 半岛铁盒.mp3");
            ps.executeUpdate();
        }
        List<Track> before = data.mapper(TrackMapper.class).findByKeys(List.of(KEY));
        assertNull(before.get(0).getTitle(), "前置：title 已清空");
        assertNull(before.get(0).getAlbumId(), "前置：归属已清空");
        MusicScanService.Result r2 = scan.scan(null, "u1");
        assertEquals(1, r2.refreshed());
        List<Track> after = data.mapper(TrackMapper.class).findByKeys(List.of(KEY));
        assertEquals("半岛铁盒", after.get(0).getTitle());
        assertNotNull(after.get(0).getAlbumId());
    }

    private static Track newTrackPatch(String objectKey, String title, String albumId) {
        Track t = new Track();
        t.setObjectKey(objectKey);
        t.setTitle(title);
        t.setAlbumId(albumId);
        return t;
    }
}
