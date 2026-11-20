package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.AlbumMapper;
import com.bb_docs.hermitix.music.mapper.ArtistMapper;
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
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * music 端点装配（M1，docs/05 MU-1~4）：响应走宿主统一信封（json() 只写 data 部分）；
 * 受保护路由挂 MusicGuard.guard（Bearer 或 ?token=），user_id 取 Principal。
 */
final class MusicEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    record Ctx(DataAccess data, MusicConfig cfg, MusicStorage storage,
               MusicScanService scan, AuthService auth) {
    }


    static void register(Router router, Ctx c) {
        Middleware guard = MusicGuard.guard(c.auth());

        router.post("/api/music/scan", guard, e -> scan(e, c));
        router.get("/api/music/artists", guard, e -> artists(e, c));
        router.get("/api/music/artists/{id}/albums", guard, e -> albumsOfArtist(e, c));
        router.get("/api/music/albums/{id}/tracks", guard, e -> tracksOfAlbum(e, c));
        router.get("/api/music/tracks", guard, e -> listTracks(e, c));
        router.get("/api/music/track/{id}/stream", guard, e -> stream(e, c));
        router.get("/api/music/favorites", guard, e -> favorites(e, c));
        router.post("/api/music/favorites", guard, e -> addFavorite(e, c));
        router.delete("/api/music/favorites/{trackId}", guard, e -> removeFavorite(e, c));
        router.get("/api/music/playlists", guard, e -> playlists(e, c));
        router.post("/api/music/playlists", guard, e -> createPlaylist(e, c));
        router.delete("/api/music/playlists/{id}", guard, e -> deletePlaylist(e, c));
        router.post("/api/music/playlists/{id}/tracks", guard, e -> addPlaylistTrack(e, c));
        router.delete("/api/music/playlists/{id}/tracks/{trackId}", guard, e -> removePlaylistTrack(e, c));
    }

    // ---------- 扫描（MU-1） ----------

    private static void scan(HttpExchange e, Ctx c) {
        String prefix = textBody(e).pathOptional("prefix").orElse(null);
        String userId = MusicGuard.userIdOf(e, c.auth());
        MusicScanService.Result r = c.scan().scan(prefix, userId);
        e.response().json(200, r);
    }

    // ---------- 三级浏览（MU-2） ----------

    private static void artists(HttpExchange e, Ctx c) {
        e.response().json(200, c.data().mapper(ArtistMapper.class).findAll());
    }

    private static void albumsOfArtist(HttpExchange e, Ctx c) {
        String artistId = e.request().pathVar("id");
        requireNonBlank(artistId, "artist id");
        List<Album> albums = c.data().mapper(AlbumMapper.class).findByArtist(artistId);
        e.response().json(200, albums);
    }

    private static void tracksOfAlbum(HttpExchange e, Ctx c) {
        String albumId = e.request().pathVar("id");
        requireNonBlank(albumId, "album id");
        e.response().json(200, c.data().mapper(TrackMapper.class).findByAlbum(albumId));
    }

    private static void listTracks(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 50), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        String query = q.get("q");
        TrackMapper mapper = c.data().mapper(TrackMapper.class);
        List<Track> items = (query == null || query.isBlank())
                ? mapper.search(null, limit, offset)
                : mapper.search(query.trim(), limit, offset);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    // ---------- 流播放（MU-3）：预签名直链，客户端对 S3 发 Range 得 206 ----------

    private static void stream(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        Track t = c.data().mapper(TrackMapper.class).findById(id);
        if (t == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        var presigned = c.storage().presign(t.getObjectKey());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("trackId", t.getId());
        out.put("url", presigned.url().toString());
        out.put("expiresInSeconds", c.cfg().s3PresignTtl());
        e.response().json(200, out);
    }

    // ---------- 收藏（MU-4） ----------

    private static void favorites(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(FavoriteMapper.class).listByUser(userId));
    }

    private static void addFavorite(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String trackId = textBody(e).pathOptional("trackId").orElse(null);
        requireNonBlank(trackId, "trackId");
        FavoriteMapper mapper = c.data().mapper(FavoriteMapper.class);
        if (mapper.countByUser(userId, trackId) == 0) {
            if (c.data().mapper(TrackMapper.class).findById(trackId) == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + trackId);
            }
            mapper.insert(UUID.randomUUID().toString(), userId, trackId);
        }
        e.response().json(200, Map.of("favorited", true, "trackId", trackId));
    }

    private static void removeFavorite(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String trackId = e.request().pathVar("trackId");
        requireNonBlank(trackId, "trackId");
        c.data().mapper(FavoriteMapper.class).delete(userId, trackId);
        e.response().noContent();
    }

    // ---------- 播放列表（MU-4） ----------

    private static void playlists(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(PlaylistMapper.class).listByUser(userId));
    }

    private static void createPlaylist(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String name = textBody(e).pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        Playlist p = new Playlist();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId);
        p.setName(name);
        p.setCreatedAt(LocalDateTime.now());
        c.data().mapper(PlaylistMapper.class).insert(p);
        e.response().json(200, p);
    }

    private static void deletePlaylist(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "playlist id");
        PlaylistMapper mapper = c.data().mapper(PlaylistMapper.class);
        mapper.deleteTracks(id);
        mapper.delete(id);
        e.response().noContent();
    }

    private static void addPlaylistTrack(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "playlist id");
        String trackId = textBody(e).pathOptional("trackId").orElse(null);
        requireNonBlank(trackId, "trackId");
        PlaylistMapper mapper = c.data().mapper(PlaylistMapper.class);
        if (mapper.findById(id) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "播放列表不存在: " + id);
        }
        if (c.data().mapper(TrackMapper.class).findById(trackId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + trackId);
        }
        Integer max = mapper.maxPosition(id);
        int position = max == null ? 1 : max + 1;
        mapper.insertTrack(UUID.randomUUID().toString(), id, trackId, position);
        e.response().json(200, Map.of("playlistId", id, "trackId", trackId, "position", position));
    }

    private static void removePlaylistTrack(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "playlist id");
        String trackId = e.request().pathVar("trackId");
        requireNonBlank(trackId, "trackId");
        c.data().mapper(PlaylistMapper.class).deleteTrack(id, trackId);
        e.response().noContent();
    }

    // ---------- 工具 ----------

    private record Body(JsonNode node) {
        java.util.Optional<String> pathOptional(String field) {
            JsonNode v = node == null ? null : node.get(field);
            return v == null || v.isNull() || v.asText().isBlank()
                    ? java.util.Optional.empty()
                    : java.util.Optional.of(v.asText());
        }
    }

    private static Body textBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            return new Body(null);
        }
        try {
            return new Body(JSON.readTree(raw));
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }

    private static int intOf(String v, int def) {
        if (v == null || v.isBlank()) {
            return def;
        }
        try {
            return Integer.parseInt(v.trim());
        } catch (NumberFormatException nfe) {
            return def;
        }
    }

    private static int clamp(int v, int min, int max) {
        return Math.max(min, Math.min(max, v));
    }
}
