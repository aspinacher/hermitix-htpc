package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.AlbumMapper;
import com.bb_docs.hermitix.music.mapper.ArtistMapper;
import com.bb_docs.hermitix.music.mapper.FavoriteMapper;
import com.bb_docs.hermitix.music.mapper.MusicPlayHistoryMapper;
import com.bb_docs.hermitix.music.mapper.PlaylistMapper;
import com.bb_docs.hermitix.music.mapper.TrackLyricMapper;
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
 * SEC-02/03 属主隔离：艺术家/专辑无 user_id，可见性一律经 music_track.user_id 推导
 * （Visible 系 mapper）；歌单写前校验 playlist 归属；非属主=不可见=404（music 契约表无 403）。
 */
final class MusicEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    record Ctx(DataAccess data, MusicConfig cfg, MusicStorage storage,
               MusicScanService scan, AuthService auth,
               com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles) {
    }


    static void register(Router router, Ctx c) {
        Middleware guard = MusicGuard.guard(c.auth());

        // 第253轮：上传音乐文件（审核发现的上传出口缺口）
        router.post("/api/music/upload", guard, e -> uploadTrack(e, c));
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
        // 第252轮：删除曲目（审核暴露的缺口）
        router.delete("/api/music/tracks/{id}", guard, e -> deleteTrack(e, c));
        router.delete("/api/music/playlists/{id}", guard, e -> deletePlaylist(e, c));
        router.post("/api/music/playlists/{id}/tracks", guard, e -> addPlaylistTrack(e, c));
        router.delete("/api/music/playlists/{id}/tracks/{trackId}", guard, e -> removePlaylistTrack(e, c));

        // 第239轮·§3 空间密码（歌单）
        router.put("/api/music/playlists/{id}/password", guard, e -> setPlaylistPassword(e, c));
        router.delete("/api/music/playlists/{id}/password", guard, e -> clearPlaylistPassword(e, c));
        router.get("/api/music/playlists/{id}/password", guard, e -> playlistPasswordState(e, c));
        router.post("/api/music/playlists/{id}/unlock", guard, e -> unlockPlaylist(e, c));
    }

    // ---------- 扫描（MU-1） ----------

    /** 第253轮：上传音乐文件（审核发现音乐域此前无上传出口，只能预置 S3 再扫描）。
     *  裸 body + query（对齐 vision/books 口径）；键按扫描约定 <prefix>/<artist>/<album>/<file>。 */
    /** 第253轮：上传音乐文件（审核发现音乐域此前无上传出口，只能预置 S3 再扫描）。
     *  裸 body + query（对齐 vision/books 口径）；键按扫描约定 <prefix>/<artist>/<album>/<file>。 */
    private static void uploadTrack(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        String filename = q.get("filename");
        requireNonBlank(filename, "filename（query 参数）");
        byte[] body = e.request().body();
        if (body == null || body.length == 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 octet-stream 音频文件）");
        }
        String artist = q.get("artist");
        String album = q.get("album");
        // 单层名字（防 ../ 穿越与多级混乱）；空 → 扫描约定的「未知」兜底
        if (artist != null && !artist.isBlank() && (artist.contains("/") || artist.contains(".."))) {
            throw new ApiException(ErrorCode.VALIDATION, "artist 不能含 / 或 ..");
        }
        if (album != null && !album.isBlank() && (album.contains("/") || album.contains(".."))) {
            throw new ApiException(ErrorCode.VALIDATION, "album 不能含 / 或 ..");
        }
        String prefix = c.cfg().musicPrefix();
        if (!prefix.endsWith("/")) prefix = prefix + "/";
        String objectKey = prefix
                + ((artist == null || artist.isBlank()) ? "未知艺术家" : artist.trim()) + "/"
                + ((album == null || album.isBlank()) ? "未知专辑" : album.trim()) + "/"
                + filename.trim();
        try {
            c.storage().put(objectKey, body, "application/octet-stream");
        } catch (RuntimeException failure) {
            // 存储不可用（降级/连不上）→ 明确外部错误，不把栈抛给前端
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，上传失败: " + failure.getMessage());
        }
        // 上传后立即按前缀扫描入库（与 media 域「上传即可见」体验一致）
        MusicScanService.Result r = c.scan().scan(prefix, MusicGuard.userIdOf(e, c.auth()));
        e.response().json(200, Map.of("objectKey", objectKey, "added", r.added()));
    }




    private static void scan(HttpExchange e, Ctx c) {
        String prefix = textBody(e).pathOptional("prefix").orElse(null);
        String userId = MusicGuard.userIdOf(e, c.auth());
        MusicScanService.Result r = c.scan().scan(prefix, userId);
        e.response().json(200, r);
    }

    // ---------- 三级浏览（MU-2） ----------

    private static void artists(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(ArtistMapper.class).findAllVisible(userId));
    }

    private static void albumsOfArtist(HttpExchange e, Ctx c) {
        String artistId = e.request().pathVar("id");
        requireNonBlank(artistId, "artist id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        List<Album> albums = c.data().mapper(AlbumMapper.class).findByArtistVisible(artistId, userId);
        e.response().json(200, albums);
    }

    private static void tracksOfAlbum(HttpExchange e, Ctx c) {
        String albumId = e.request().pathVar("id");
        requireNonBlank(albumId, "album id");
        String userId = MusicGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(TrackMapper.class).findByAlbumVisible(albumId, userId));
    }

    private static void listTracks(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 50), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        String query = q.get("q");
        String facetNode = q.get("node");
        TrackMapper mapper = c.data().mapper(TrackMapper.class);
        List<Track> items;
        if (facetNode != null && !facetNode.isBlank()) {
            items = mapper.listVisibleByNode(userId, facetNode.trim(),
                    (query == null || query.isBlank()) ? null : query.trim(), limit, offset);
        } else {
            items = (query == null || query.isBlank())
                    ? mapper.searchVisible(userId, null, limit, offset)
                    : mapper.searchVisible(userId, query.trim(), limit, offset);
        }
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
        String userId = MusicGuard.userIdOf(e, c.auth());
        Track t = c.data().mapper(TrackMapper.class).findByIdVisible(id, userId);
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
            if (c.data().mapper(TrackMapper.class).findByIdVisible(trackId, userId) == null) {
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
        // 第235轮·批H：歌单可选绑定对象存储与路径
        String profileId = textBody(e).pathOptional("storageProfileId").orElse(null);
        String prefix = textBody(e).pathOptional("storagePrefix").orElse(null);
        validateStorageBinding(c, profileId, prefix, "歌单");
        Playlist p = new Playlist();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId);
        p.setName(name);
        p.setCreatedAt(LocalDateTime.now());
        p.setStorageProfileId(profileId);
        p.setStoragePrefix(prefix);
        c.data().mapper(PlaylistMapper.class).insert(p);
        e.response().json(200, p);
    }

    /** 第239轮·§3 空间密码：设/改歌单口令（仅属主；只写不回读）。 */
    private static void setPlaylistPassword(HttpExchange e, Ctx c) {
        Playlist p = ownedPlaylist(e, c);
        String raw = textBody(e).pathOptional("password").orElse(null);
        try {
            com.bb_docs.hermitix.server.api.security.Passwords.requireStrength(raw);
        } catch (IllegalArgumentException bad) {
            throw new ApiException(ErrorCode.VALIDATION, bad.getMessage());
        }
        c.data().mapper(PlaylistMapper.class).setPassword(p.getId(),
                com.bb_docs.hermitix.server.api.security.Passwords.hash(raw));
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("music:playlist:" + p.getId());
        e.response().json(200, Map.of("id", p.getId(), "hasPassword", true));
    }

    /** 第239轮：取消歌单口令（仅属主）。 */
    private static void clearPlaylistPassword(HttpExchange e, Ctx c) {
        Playlist p = ownedPlaylist(e, c);
        c.data().mapper(PlaylistMapper.class).clearPassword(p.getId());
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("music:playlist:" + p.getId());
        e.response().json(200, Map.of("id", p.getId(), "hasPassword", false));
    }

    /** 第239轮：查询是否加锁（只回布尔）。 */
    private static void playlistPasswordState(HttpExchange e, Ctx c) {
        Playlist p = ownedPlaylist(e, c);
        e.response().json(200, Map.of("id", p.getId(), "hasPassword", p.isPasswordEnabled()));
    }

    /** 第239轮：解锁 → 签发短期令牌（8h）；口令错误 423（不透细节）。 */
    private static void unlockPlaylist(HttpExchange e, Ctx c) {
        Playlist p = ownedPlaylist(e, c);
        if (!p.isPasswordEnabled()) {
            e.response().json(200, Map.of("locked", false));
            return;
        }
        String raw = textBody(e).pathOptional("password").orElse(null);
        if (raw == null || !com.bb_docs.hermitix.server.api.security.Passwords.verify(raw, p.getPasswordHash())) {
            throw new ApiException(ErrorCode.LOCKED, "口令不正确");
        }
        String token = com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.issue("music:playlist:" + p.getId());
        e.response().json(200, Map.of("locked", false, "token", token,
                "expiresInSeconds", com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.TTL_SECONDS));
    }

    /** 第239轮：取「属主自己的歌单」，非属主/不存在一律 404（不可见=不存在）。 */
    private static Playlist ownedPlaylist(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        if (id == null || id.isBlank()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "歌单不存在或无权操作");
        }
        Playlist p = c.data().mapper(PlaylistMapper.class).findById(id);
        if (p == null || !userId.equals(p.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "歌单不存在或无权操作");
        }
        return p;
    }

    /** 第239轮：锁定期禁改动曲目（加/删均需有效解锁令牌）。 */
    private static void requirePlaylistUnlocked(HttpExchange e, Ctx c, String id) {
        Playlist p = c.data().mapper(PlaylistMapper.class).findById(id);
        if (p == null || !p.isPasswordEnabled()) {
            return;
        }
        String token = e.request().header("X-Space-Unlock");
        if (!com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.valid("music:playlist:" + id, token)) {
            throw new ApiException(ErrorCode.LOCKED, "歌单已加锁，请先解锁");
        }
    }

    /** 第235轮·批H：存储绑定校验（三域共用规则：停用拒用 + 路径禁穿越）。 */
    private static void validateStorageBinding(Ctx c, String profileId, String prefix, String what) {
        if (profileId != null && !profileId.isBlank()) {
            var found = c.storageProfiles() == null
                    ? java.util.Optional.<com.bb_docs.hermitix.server.api.storage.StorageProfileView>empty()
                    : c.storageProfiles().find(profileId);
            if (found.isPresent() && !found.get().enabled()) {
                throw new com.bb_docs.hermitix.server.api.http.ApiException(
                        com.bb_docs.hermitix.server.api.http.ErrorCode.VALIDATION, "所选存储配置已停用: " + profileId);
            }
        }
        if (prefix != null && !prefix.isBlank()
                && (prefix.contains("..") || prefix.contains("\\") || prefix.startsWith("/"))) {
            throw new com.bb_docs.hermitix.server.api.http.ApiException(
                    com.bb_docs.hermitix.server.api.http.ErrorCode.VALIDATION,
                    what + "存储路径非法（禁 .. 反斜杠 开头斜杠）: " + prefix);
        }
    }

    /** SEC-03：删前校验 playlist 归属；非属主与不存在同样 404（不可见=不存在）。 */
    /** 第252轮·审核暴露的缺口：删除曲目（此前无 DELETE 端点）。SEC-02：属主校验走 findByIdVisible。 */
    private static void deleteTrack(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "track id");
        Track track = c.data().mapper(TrackMapper.class).findByIdVisible(id, userId);
        if (track == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + id);
        }
        // MUS-15（第264轮）：歌词随行删除（防孤儿行；track_id 唯一键下曲目重入库也无残留冲突）
        c.data().mapper(TrackLyricMapper.class).deleteByTrackId(id);
        // COM-11：播放历史随行删除（防孤儿行；歌词随行同纪律）
        c.data().mapper(MusicPlayHistoryMapper.class).deleteByTrackId(id);
        c.data().mapper(TrackMapper.class).delete(id);
        e.response().noContent();
    }


    private static void deletePlaylist(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "playlist id");
        PlaylistMapper mapper = c.data().mapper(PlaylistMapper.class);
        Playlist playlist = mapper.findById(id);
        if (playlist == null || !userId.equals(playlist.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "播放列表不存在: " + id);
        }
        mapper.deleteTracks(id);
        mapper.delete(id);
        e.response().noContent();
    }

    /** SEC-02+03：playlist 与曲目都按请求者可见性校验；同曲目可重复入队（D-MUS-03）。 */
    private static void addPlaylistTrack(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "playlist id");
        String trackId = textBody(e).pathOptional("trackId").orElse(null);
        requireNonBlank(trackId, "trackId");
        PlaylistMapper mapper = c.data().mapper(PlaylistMapper.class);
        Playlist playlist = mapper.findById(id);
        if (playlist == null || !userId.equals(playlist.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "播放列表不存在: " + id);
        }
        // 第239轮·§3：锁定期禁改动曲目
        requirePlaylistUnlocked(e, c, id);
        if (c.data().mapper(TrackMapper.class).findByIdVisible(trackId, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + trackId);
        }
        Integer max = mapper.maxPosition(id);
        int position = max == null ? 1 : max + 1;
        mapper.insertTrack(UUID.randomUUID().toString(), id, trackId, position);
        e.response().json(200, Map.of("playlistId", id, "trackId", trackId, "position", position));
    }

    /** SEC-03：删曲前校验 playlist 归属；属主删除按 trackId 一次删全部同曲目行（D-MUS-03）。 */
    private static void removePlaylistTrack(HttpExchange e, Ctx c) {
        String userId = MusicGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "playlist id");
        String trackId = e.request().pathVar("trackId");
        requireNonBlank(trackId, "trackId");
        PlaylistMapper mapper = c.data().mapper(PlaylistMapper.class);
        Playlist playlist = mapper.findById(id);
        if (playlist == null || !userId.equals(playlist.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "播放列表不存在: " + id);
        }
        // 第239轮·§3：锁定期禁改动曲目（第246轮修正：原误插在属主校验 if 块内，对合法歌单永不生效）
        requirePlaylistUnlocked(e, c, id);
        mapper.deleteTrack(id, trackId);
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
