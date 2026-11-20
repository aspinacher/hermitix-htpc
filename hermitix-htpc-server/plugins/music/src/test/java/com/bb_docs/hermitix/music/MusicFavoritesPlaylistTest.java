package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.AlbumMapper;
import com.bb_docs.hermitix.music.mapper.ArtistMapper;
import com.bb_docs.hermitix.music.mapper.FavoriteMapper;
import com.bb_docs.hermitix.music.mapper.PlaylistMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.Album;
import com.bb_docs.hermitix.music.model.Artist;
import com.bb_docs.hermitix.music.model.Playlist;
import com.bb_docs.hermitix.music.model.Track;
import com.bb_docs.hermitix.music.service.MusicScanService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** MU-4：收藏与播放列表（H2 真实迁移 + mapper 语义）。 */
class MusicFavoritesPlaylistTest {

    private MusicH2DataAccess data;
    private String trackId;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        // 造一条曲目：走真实扫描路径
        MusicScanService scan = new MusicScanService(
                com.bb_docs.hermitix.music.service.MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/周杰伦/范特西/01 - 爱情悬崖.mp3"));
        scan.scan(null, "u1");
        trackId = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0).getId();
    }

    @Test
    @DisplayName("收藏：插入/查重/列表带元数据/取消")
    void favoriteLifecycle() {
        FavoriteMapper fav = data.mapper(FavoriteMapper.class);
        fav.insert(UUID.randomUUID().toString(), "u1", trackId);
        assertEquals(1, fav.countByUser("u1", trackId));
        List<Track> list = fav.listByUser("u1");
        assertEquals(1, list.size());
        assertEquals("爱情悬崖", list.get(0).getTitle());
        assertEquals("周杰伦", list.get(0).getArtistName());
        fav.delete("u1", trackId);
        assertEquals(0, fav.countByUser("u1", trackId));
        assertTrue(fav.listByUser("u1").isEmpty());
    }

    @Test
    @DisplayName("播放列表：创建/追加曲目位置递增/移除曲目/删除列表")
    void playlistLifecycle() {
        PlaylistMapper pl = data.mapper(PlaylistMapper.class);
        Playlist p = new Playlist();
        p.setId(UUID.randomUUID().toString());
        p.setUserId("u1");
        p.setName("我的歌单");
        p.setCreatedAt(LocalDateTime.now());
        pl.insert(p);

        pl.insertTrack(UUID.randomUUID().toString(), p.getId(), trackId, pl.maxPosition(p.getId()) == null ? 1 : pl.maxPosition(p.getId()) + 1);
        pl.insertTrack(UUID.randomUUID().toString(), p.getId(), trackId, pl.maxPosition(p.getId()) + 1);
        List<Track> tracks = pl.listTracks(p.getId());
        assertEquals(2, tracks.size());
        assertEquals(1, tracks.get(0).getPlaylistPosition());
        assertEquals(2, tracks.get(1).getPlaylistPosition());

        pl.deleteTrack(p.getId(), trackId);
        assertEquals(0, pl.listTracks(p.getId()).size());

        pl.deleteTracks(p.getId());
        pl.delete(p.getId());
        assertNull(pl.findById(p.getId()));
    }
}
