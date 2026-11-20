package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import com.bb_docs.hermitix.vision.service.VisionStorage;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/** vision 端点装配（M2，docs/05 VI-1~3）：宿主统一信封（json() 只写 data）。 */
final class VisionEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    record Ctx(DataAccess data, VisionConfig cfg, VisionStorage storage,
               VisionScanService scan, AuthService auth) {
    }

    private VisionEndpoints() {
    }

    static void register(Router router, Ctx c) {
        Middleware guard = VisionGuard.guard(c.auth());

        router.post("/api/vision/scan", guard, e -> scan(e, c));
        router.get("/api/vision/dates", guard, e -> dates(e, c));
        router.get("/api/vision/photos", guard, e -> timeline(e, c));
        router.get("/api/vision/photo/{id}/thumb", guard, e -> thumb(e, c));
        router.get("/api/vision/albums", guard, e -> albums(e, c));
        router.post("/api/vision/albums", guard, e -> createAlbum(e, c));
        router.delete("/api/vision/albums/{id}", guard, e -> deleteAlbum(e, c));
        router.get("/api/vision/albums/{id}/photos", guard, e -> albumPhotos(e, c));
        router.post("/api/vision/albums/{id}/photos", guard, e -> addAlbumPhoto(e, c));
        router.delete("/api/vision/albums/{id}/photos/{photoId}", guard, e -> removeAlbumPhoto(e, c));
    }

    // ---------- 扫描（VI-1） ----------

    private static void scan(HttpExchange e, Ctx c) {
        String prefix = textBody(e).pathOptional("prefix").orElse(null);
        String userId = VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, c.scan().scan(prefix, userId));
    }

    // ---------- 时间线（VI-2） ----------

    private static void dates(HttpExchange e, Ctx c) {
        e.response().json(200, c.data().mapper(PhotoMapper.class).dates());
    }

    private static void timeline(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 60), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        String date = q.get("date");
        List<Photo> items = c.data().mapper(PhotoMapper.class).timeline(date, limit, offset);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("date", date);
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    /** 缩略图直链（v1 = 原图预签名；真实缩略图生成后续排期） */
    private static void thumb(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "photo id");
        Photo p = c.data().mapper(PhotoMapper.class).findById(id);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + id);
        }
        var presigned = c.storage().presign(p.getObjectKey());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("photoId", p.getId());
        out.put("url", presigned.url().toString());
        out.put("expiresInSeconds", c.cfg().s3PresignTtl());
        e.response().json(200, out);
    }

    // ---------- 相册（VI-3） ----------

    private static void albums(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(AlbumMapper.class).listByUser(userId));
    }

    private static void createAlbum(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String name = textBody(e).pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        Album a = new Album();
        a.setId(UUID.randomUUID().toString());
        a.setUserId(userId);
        a.setName(name);
        a.setCreatedAt(LocalDateTime.now());
        c.data().mapper(AlbumMapper.class).insert(a);
        e.response().json(200, a);
    }

    private static void deleteAlbum(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        mapper.deletePhotos(id);
        mapper.delete(id);
        e.response().noContent();
    }

    private static void albumPhotos(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        e.response().json(200, c.data().mapper(AlbumMapper.class).listPhotos(id));
    }

    private static void addAlbumPhoto(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        String photoId = textBody(e).pathOptional("photoId").orElse(null);
        requireNonBlank(photoId, "photoId");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        if (mapper.findById(id) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + id);
        }
        if (c.data().mapper(PhotoMapper.class).findById(photoId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + photoId);
        }
        mapper.insertPhoto(UUID.randomUUID().toString(), id, photoId);
        e.response().json(200, Map.of("albumId", id, "photoId", photoId));
    }

    private static void removeAlbumPhoto(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        String photoId = e.request().pathVar("photoId");
        requireNonBlank(photoId, "photoId");
        c.data().mapper(AlbumMapper.class).deletePhoto(id, photoId);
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
