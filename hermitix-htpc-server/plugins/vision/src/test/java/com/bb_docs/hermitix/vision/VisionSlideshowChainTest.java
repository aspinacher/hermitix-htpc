package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Passwords;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.AnnotationMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Annotation;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.AlbumUnlockRegistry;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionStorage;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * VIS-16 幻灯片放映 · 服务端契约链（M3 口径，需求文档优先）：
 * 放映会话/计时参数与 captions/slideshow-config 端点均列 M4+（01-R3a Q7 终签/T-VIS-05/C6 盘点删除），
 * M3 服务端只保三件事——
 * ① 放映源门禁：加锁相册的放映取数（albumPhotos）必须先解锁（423 + X-Space-Unlock 复用）；
 * ② 解说兜底源：photoDetail 的 annotations 全文（T-VIS-05：服务端无 description，兜底源=批注）；
 * ③ 源洁净：回收站照片不进放映源（相册清单/时间线），但 photoDetail 仍可读（放映快照固化场景）。
 */
class VisionSlideshowChainTest {

    private VisionH2DataAccess data;
    private VisionTestRouter router;

    @BeforeEach
    void setUp() {
        AlbumUnlockRegistry.clear();
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        router = new VisionTestRouter();
        VisionEndpoints.register(router, new VisionEndpoints.Ctx(
                data, VisionConfig.empty(), VisionStorage.degraded(VisionConfig.empty()),
                null, null, null, new VisionTestAuthService(), null, null));
    }

    @AfterEach
    void tearDown() {
        AlbumUnlockRegistry.clear();
    }

    @Test
    @DisplayName("锁相册放映门禁：未解锁 423 → 解锁发令牌 → 带 X-Space-Unlock 取源 200")
    @SuppressWarnings("unchecked")
    void lockedAlbumSlideshowGate() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/slide.jpg");
        String albumId = insertAlbum("u1", "放映相册");
        data.mapper(AlbumMapper.class).insertPhoto(UUID.randomUUID().toString(), albumId, pid);
        invoke("PUT", "/api/vision/albums/{id}/password", Map.of("id", albumId),
                "{\"password\":\"slide-123\"}", "u1");

        // 放映取数（相册照片清单）未解锁 → 423（前端据此弹密码框，SC-05 步 3）
        ApiException locked = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/vision/albums/{id}/photos", Map.of("id", albumId), null, "u1"));
        assertEquals(ErrorCode.LOCKED, locked.code());
        assertEquals(423, locked.httpStatus());

        // 解锁（口令错误 423 不提示细节）
        ApiException wrong = assertThrows(ApiException.class, () -> invoke(
                "POST", "/api/vision/albums/{id}/unlock", Map.of("id", albumId),
                "{\"password\":\"nope\"}", "u1"));
        assertEquals(ErrorCode.LOCKED, wrong.code());
        VisionTestExchange.CapturedResponse ok = (VisionTestExchange.CapturedResponse) invoke(
                "POST", "/api/vision/albums/{id}/unlock", Map.of("id", albumId),
                "{\"password\":\"slide-123\"}", "u1").response();
        assertEquals(200, ok.status());
        String token = String.valueOf(((Map<String, Object>) ok.body()).get("token"));

        // 带令牌取源 → 放映列表（首图源=相册照片清单）
        HttpExchange read = invokeWithHeader("GET", "/api/vision/albums/{id}/photos",
                Map.of("id", albumId), null, "u1", "X-Space-Unlock", token);
        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) read.response();
        assertEquals(200, res.status());
        List<Photo> items = (List<Photo>) res.body();
        assertEquals(1, items.size());
        assertEquals(pid, items.get(0).getId());
    }

    @Test
    @DisplayName("解说兜底源：photoDetail 回 annotations 全文（T-VIS-05：无 description，兜底源=批注）")
    @SuppressWarnings("unchecked")
    void captionFallbackSourceIsAnnotations() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/caption.jpg");
        insertAnnotation(pid, "1962 年，爷爷在戈壁滩第一口井边");
        insertAnnotation(pid, "那年风很大，但井水很甜");

        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) invoke(
                "GET", "/api/vision/photo/{id}", Map.of("id", pid), null, "u1").response();
        assertEquals(200, res.status());
        Map<String, Object> body = (Map<String, Object>) res.body();
        assertNotNull(body.get("photo"), "聚合详情带 photo");
        List<Annotation> annotations = (List<Annotation>) body.get("annotations");
        assertEquals(2, annotations.size(), "放映解说兜底源=批注全文（VIS-21 契约）");
        assertTrue(annotations.stream().anyMatch(a -> "1962 年，爷爷在戈壁滩第一口井边".equals(a.getBody())));
        assertFalse(body.containsKey("description"),
                "服务端无 description 字段（T-VIS-05 实证）——客户端 M3 兜底按 annotations 拼接，captions 端点 M4+");
    }

    @Test
    @DisplayName("源洁净：回收站照片不进放映源（相册清单/时间线）；photoDetail 仍可读（快照固化场景）")
    @SuppressWarnings("unchecked")
    void trashedExcludedFromSlideshowSources() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/gone.jpg");
        String albumId = insertAlbum("u1", "洁净相册");
        data.mapper(AlbumMapper.class).insertPhoto(UUID.randomUUID().toString(), albumId, pid);

        // 放映中另一设备删除当前照片（新成员二十问 Q3）：软删后源列表立即不含该照片
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u1");

        List<Photo> albumPhotos = data.mapper(AlbumMapper.class).listPhotos(albumId);
        assertTrue(albumPhotos.isEmpty(), "相册放映源不含已删照片");
        VisionTestExchange.CapturedResponse timeline = (VisionTestExchange.CapturedResponse) invoke(
                "GET", "/api/vision/photos", Map.of(), null, "u1").response();
        List<Photo> items = (List<Photo>) ((Map<String, Object>) timeline.body()).get("items");
        assertTrue(items.stream().noneMatch(p -> pid.equals(p.getId())), "全部照片放映源不含已删照片");

        // 快照固化：已入列的放映继续走 photoDetail 取解说/详情——软删不切断读路径（可还原语义）
        VisionTestExchange.CapturedResponse detail = (VisionTestExchange.CapturedResponse) invoke(
                "GET", "/api/vision/photo/{id}", Map.of("id", pid), null, "u1").response();
        assertEquals(200, detail.status(), "放映快照内读取不因软删 404");
        assertNotNull(((Map<String, Object>) detail.body()).get("photo"));
    }

    // ---------- 夹具 ----------

    private String seedPhoto(String userId, String objectKey) {
        String gid = VisionGuard.resolveGalleryId(data, null, userId, "photos/");
        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId);
        p.setObjectKey(objectKey);
        p.setGalleryId(gid);
        p.setFormat("jpg");
        p.setTakenAt(LocalDateTime.now());
        p.setCreatedAt(LocalDateTime.now());
        data.mapper(PhotoMapper.class).insert(p);
        return p.getId();
    }

    private String insertAlbum(String userId, String name) {
        Album album = new Album();
        album.setId(UUID.randomUUID().toString());
        album.setUserId(userId);
        album.setName(name);
        album.setCreatedAt(LocalDateTime.now());
        data.mapper(AlbumMapper.class).insert(album);
        return album.getId();
    }

    private void insertAnnotation(String photoId, String body) {
        Annotation anno = new Annotation();
        anno.setId(UUID.randomUUID().toString());
        anno.setPhotoId(photoId);
        anno.setUserId("u1");
        anno.setBody(body);
        anno.setCreatedAt(LocalDateTime.now());
        anno.setUpdatedAt(LocalDateTime.now());
        data.mapper(AnnotationMapper.class).insert(anno);
    }

    private HttpExchange invoke(String method, String path, Map<String, String> pathVars,
                                String body, String userId) throws Exception {
        return invokeWithHeader(method, path, pathVars, body, userId, null, null);
    }

    private HttpExchange invokeWithHeader(String method, String path, Map<String, String> pathVars,
                                          String body, String userId, String header, String value) throws Exception {
        VisionTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        VisionTestExchange exchange = header == null
                ? new VisionTestExchange(method, path, pathVars, body)
                : new VisionTestExchange(method, path, pathVars, body, Map.of(header, value));
        exchange.attr(VisionGuard.PRINCIPAL_ATTR, new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }
}
