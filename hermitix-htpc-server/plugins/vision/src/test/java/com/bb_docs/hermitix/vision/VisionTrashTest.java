package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.AnnotationMapper;
import com.bb_docs.hermitix.vision.mapper.CategoryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoTrashMapper;
import com.bb_docs.hermitix.vision.mapper.TagMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Annotation;
import com.bb_docs.hermitix.vision.model.Category;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.model.Tag;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionStorage;
import com.bb_docs.hermitix.vision.service.VisionUploadService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * VIS-35 回收站（端点级，H2+Flyway V11 真实迁移）：软删元数据/浏览隐藏/还原回原位（关联不脱链）/
 * 批量还原部分成功/属主权限/404 隐私口径/到期清理边界/降级存储 502/重传去重不遮蔽/迁移列存在。
 */
class VisionTrashTest {

    private VisionH2DataAccess data;
    private VisionTestRouter router;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        router = new VisionTestRouter();
        // storage=降级实例：软删/还原/列表不触碰存储；彻底删路径在端点级断 502（成功路径见 VisionTrashServiceTest）
        VisionEndpoints.register(router, new VisionEndpoints.Ctx(
                data, VisionConfig.empty(), VisionStorage.degraded(VisionConfig.empty()),
                null, null, null, new VisionTestAuthService(), null, null));
    }

    // ---------- 软删（DELETE /photo/{id} 行为变更：硬删 → 进回收站） ----------

    @Test
    @DisplayName("软删返回 trash 元数据；行/批注/分类链接保留；时间线/日期/相册清单全部隐藏")
    @SuppressWarnings("unchecked")
    void softDeleteMetadataAndHiddenFromBrowse() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/trash-target.jpg", LocalDateTime.of(2026, 3, 15, 10, 0));
        String gid = galleryOf("u1");
        // 关联登记：批注 + 分类链接 + 相册链接（还原不脱链的前提数据）
        insertAnnotation(pid, "软删前批注");
        Category cat = insertCategory(gid, "旅行");
        data.mapper(CategoryMapper.class).insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), pid);
        String albumId = insertAlbum("u1", "放映相册");
        data.mapper(AlbumMapper.class).insertPhoto(UUID.randomUUID().toString(), albumId, pid);

        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) invoke(
                "DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u1").response();
        assertEquals(200, res.status());
        Map<String, Object> body = (Map<String, Object>) res.body();
        assertEquals(Boolean.TRUE, body.get("deleted"), "CT-13：软删返回 trash 元数据");
        assertEquals(pid, body.get("photoId"));
        assertNotNull(body.get("deletedAt"));
        assertNotNull(body.get("purgeAfter"));
        assertEquals(30, body.get("retentionDays"), "30 天唯一保留期（FM-VIS-35）");
        LocalDateTime deletedAt = (LocalDateTime) body.get("deletedAt");
        LocalDateTime purgeAfter = (LocalDateTime) body.get("purgeAfter");
        assertEquals(30, java.time.Duration.between(deletedAt, purgeAfter).toDays(), "purge_after=deleted_at+30d");

        // 行与关联保留（可还原的根基）
        Photo row = data.mapper(PhotoMapper.class).findById(pid);
        assertNotNull(row, "软删不删行（D-VIS-01 处置：延迟清理）");
        assertNotNull(row.getDeletedAt());
        assertEquals(1, data.mapper(AnnotationMapper.class).listByPhoto(pid).size(), "批注保留");
        assertEquals(1, data.mapper(CategoryMapper.class).listByPhoto(pid).size(), "分类链接保留");

        // 浏览面隐藏：时间线（含筛选路径）/日期/相册清单
        assertEquals(0, timelineItems("u1", pid), "时间线不含已删照片");
        assertEquals(0, timelineFiltered("u1", "软删前批注", pid), "筛选时间线不含已删照片");
        List<String> dates = (List<String>) bodyOf(invoke("GET", "/api/vision/dates", Map.of(), null, "u1"));
        assertFalse(dates.contains("2026-03-15"), "日期头不含已删照片日期");
        List<Photo> albumPhotos = data.mapper(AlbumMapper.class).listPhotos(albumId);
        assertTrue(albumPhotos.stream().noneMatch(p -> p.getId().equals(pid)), "相册清单不含已删照片");
    }

    @Test
    @DisplayName("重复软删幂等：返回原元数据（deletedAt 不变）")
    @SuppressWarnings("unchecked")
    void softDeleteIdempotent() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/twice.jpg", null);
        Map<String, Object> first = (Map<String, Object>) bodyOf(invoke("DELETE", "/api/vision/photo/{photoId}",
                Map.of("photoId", pid), null, "u1"));
        Map<String, Object> second = (Map<String, Object>) bodyOf(invoke("DELETE", "/api/vision/photo/{photoId}",
                Map.of("photoId", pid), null, "u1"));
        // H2 TIMESTAMP 微秒精度对纳秒舍入——幂等比较容忍亚秒级差（关键是不产生新时点）
        assertTrue(subSecondSame((LocalDateTime) first.get("deletedAt"), (LocalDateTime) second.get("deletedAt")),
                "幂等：保留首次软删时点");
        assertTrue(subSecondSame((LocalDateTime) first.get("purgeAfter"), (LocalDateTime) second.get("purgeAfter")));
    }

    @Test
    @DisplayName("软删权限：非图库成员 403；editor 成员可删（owner/editor 口径不变）")
    void softDeletePermission() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/perm.jpg", null);
        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u2"));
        assertEquals(ErrorCode.FORBIDDEN, foreign.code(), "非成员删除 403（requireRole 口径不变）");
        String gid = galleryOf("u1");
        data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).insertMember(gid, "u2", "editor");
        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) invoke(
                "DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u2").response();
        assertEquals(200, res.status(), "editor 可删（行为与原硬删一致）");
    }

    @Test
    @DisplayName("照片不存在 404")
    void softDeleteMissing404() {
        ApiException missing = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", "no-such-id"), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());
    }

    // ---------- 回收站列表 ----------

    @Test
    @DisplayName("列表=属主作用域+倒计时列+分页；他人照片不可见")
    @SuppressWarnings("unchecked")
    void trashListScopedAndPaged() throws Exception {
        String p1 = seedPhoto("u1", "photos/u1/a.jpg", null);
        String p2 = seedPhoto("u1", "photos/u1/b.jpg", null);
        String p3 = seedPhoto("u1", "photos/u1/c.jpg", null);
        String other = seedPhoto("u2", "photos/u2/x.jpg", null);
        for (String pid : List.of(p1, p2, p3, other)) {
            invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null,
                    pid.equals(other) ? "u2" : "u1");
        }
        Map<String, Object> all = (Map<String, Object>) bodyOf(invoke("GET", "/api/vision/trash", Map.of(), null, "u1"));
        assertEquals(3L, ((Number) all.get("total")).longValue(), "仅本人已删计数");
        List<Map<String, Object>> items = (List<Map<String, Object>>) all.get("items");
        assertEquals(3, items.size());
        assertTrue(items.stream().noneMatch(m -> other.equals(m.get("photoId"))), "他人照片不可见");
        Map<String, Object> item = items.stream().filter(m -> p1.equals(m.get("photoId"))).findFirst().orElseThrow();
        assertEquals(30L, ((Number) item.get("daysLeft")).longValue(), "倒计时列≈30 天");
        assertNotNull(item.get("deletedAt"));
        assertNotNull(item.get("purgeAfter"));
        assertNotNull(item.get("takenAt"));

        Map<String, Object> page = (Map<String, Object>) bodyOf(invokeWithQuery("GET", "/api/vision/trash", "limit=2&offset=1", null, "u1"));
        assertEquals(2, ((List<?>) page.get("items")).size());
        assertEquals(3L, ((Number) page.get("total")).longValue(), "total 不受分页影响");
    }

    @Test
    @DisplayName("第295轮·回收站 DTO 名称批：列表项含 name(原文件名)/albumName/categoryName；既有字段只增不减")
    @SuppressWarnings("unchecked")
    void trashListIncludesNameAndAlbumCategory() throws Exception {
        // 上传链路键形：<目录前缀><uuid>-<原文件名> → name 剥离 UUID 前缀后=原文件名
        String uploadKey = "photos/upload/" + UUID.randomUUID() + "-日落_beach.jpg";
        String p1 = seedPhoto("u1", uploadKey, null);
        String gid = galleryOf("u1");
        Category cat = insertCategory(gid, "旅行");
        data.mapper(CategoryMapper.class).insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), p1);
        String albumId = insertAlbum("u1", "2026夏");
        data.mapper(AlbumMapper.class).insertPhoto(UUID.randomUUID().toString(), albumId, p1);
        // 扫描链路键形：无 UUID 前缀 → name=键最后一段
        String p2 = seedPhoto("u1", "photos/travel/2024-summer.jpg", null);
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", p1), null, "u1");
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", p2), null, "u1");

        Map<String, Object> all = (Map<String, Object>) bodyOf(invoke("GET", "/api/vision/trash", Map.of(), null, "u1"));
        List<Map<String, Object>> items = (List<Map<String, Object>>) all.get("items");
        assertEquals(2, items.size());
        Map<String, Object> withLinks = items.stream().filter(m -> p1.equals(m.get("photoId"))).findFirst().orElseThrow();
        assertEquals("日落_beach.jpg", withLinks.get("name"), "name=原文件名（剥上传 UUID 前缀）");
        assertEquals("2026夏", withLinks.get("albumName"), "albumName=相册名（JOIN 聚合）");
        assertEquals("旅行", withLinks.get("categoryName"), "categoryName=分类名（JOIN 聚合）");
        Map<String, Object> noLinks = items.stream().filter(m -> p2.equals(m.get("photoId"))).findFirst().orElseThrow();
        assertEquals("2024-summer.jpg", noLinks.get("name"), "扫描链路键：name=键最后一段");
        assertNull(noLinks.get("albumName"), "无相册链接 → null（附加字段口径）");
        assertNull(noLinks.get("categoryName"), "无分类链接 → null");
        // 既有消费面零破坏：回收站项形状只增不减（旧前端忽略新字段不报错）
        for (String field : List.of("photoId", "format", "fileSize", "width", "height", "takenAt",
                "deletedAt", "purgeAfter", "daysLeft", "galleryId")) {
            assertTrue(withLinks.containsKey(field), "既有字段保留: " + field);
            assertTrue(noLinks.containsKey(field), "既有字段保留: " + field);
        }
        assertEquals("jpg", withLinks.get("format"), "既有字段值回归");
        assertEquals(1024L, ((Number) withLinks.get("fileSize")).longValue());
    }

    // ---------- 还原 ----------

    @Test
    @DisplayName("还原回原时间线位置；分类/标签/相册/批注全不脱链（FM-VIS-35）")
    @SuppressWarnings("unchecked")
    void restoreReturnsToOriginalPositionWithLinks() throws Exception {
        LocalDateTime taken = LocalDateTime.of(2026, 1, 5, 8, 30);
        String pid = seedPhoto("u1", "photos/u1/restore.jpg", taken);
        String gid = galleryOf("u1");
        insertAnnotation(pid, "还原批注");
        Category cat = insertCategory(gid, "家庭");
        data.mapper(CategoryMapper.class).insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), pid);
        Tag tag = insertTag(gid, "风景");
        data.mapper(TagMapper.class).link(pid, tag.getId());
        String albumId = insertAlbum("u1", "还原相册");
        data.mapper(AlbumMapper.class).insertPhoto(UUID.randomUUID().toString(), albumId, pid);

        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u1");
        assertEquals(0, timelineItems("u1", pid));

        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) invoke(
                "POST", "/api/vision/trash/restore", Map.of(),
                idsJson(pid), "u1").response();
        assertEquals(200, res.status());
        Map<String, Object> body = (Map<String, Object>) res.body();
        assertEquals(List.of(pid), body.get("restored"));
        assertEquals(1, body.get("restoredCount"));

        // 回原时间线位置（takenAt 不变 → 原日期分组原位）
        assertEquals(1, timelineItems("u1", pid), "还原后回时间线");
        List<String> dates = (List<String>) bodyOf(invoke("GET", "/api/vision/dates", Map.of(), null, "u1"));
        assertTrue(dates.contains("2026-01-05"), "回到原日期分组（位置=原 takenAt）");
        // 关联不脱链
        assertEquals(1, data.mapper(AnnotationMapper.class).listByPhoto(pid).size());
        assertEquals(1, data.mapper(CategoryMapper.class).listByPhoto(pid).size());
        assertEquals(1, data.mapper(TagMapper.class).listByPhoto(pid).size());
        assertTrue(data.mapper(AlbumMapper.class).listPhotos(albumId).stream().anyMatch(p -> p.getId().equals(pid)));
        assertNull(data.mapper(PhotoMapper.class).findById(pid).getDeletedAt(), "软删列已清");
    }

    @Test
    @DisplayName("批量还原部分成功：有效还原；不存在/未删/他人计入 unknown（不可见=不存在）")
    @SuppressWarnings("unchecked")
    void restoreBatchPartialSuccess() throws Exception {
        String a = seedPhoto("u1", "photos/u1/r1.jpg", null);
        String b = seedPhoto("u1", "photos/u1/r2.jpg", null);
        String active = seedPhoto("u1", "photos/u1/r3.jpg", null);
        String foreign = seedPhoto("u2", "photos/u2/r4.jpg", null);
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", a), null, "u1");
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", b), null, "u1");
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", foreign), null, "u2");

        Map<String, Object> body = (Map<String, Object>) bodyOf(invoke("POST", "/api/vision/trash/restore", Map.of(),
                idsJson(a, b, "ghost-id", active, foreign),
                "u1"));
        assertEquals(List.of(a, b), body.get("restored"), "有效 id 全部还原");
        assertEquals(2, body.get("restoredCount"));
        List<String> unknown = (List<String>) body.get("unknown");
        assertEquals(3, unknown.size(), "ghost/未删/他人 → unknown");
        assertTrue(unknown.contains("ghost-id") && unknown.contains(active) && unknown.contains(foreign));
    }

    @Test
    @DisplayName("还原缺 photoIds → 400；空 body → 400")
    void restoreValidation() {
        ApiException missing = assertThrows(ApiException.class,
                () -> invoke("POST", "/api/vision/trash/restore", Map.of(), "{}", "u1"));
        assertEquals(ErrorCode.BAD_REQUEST, missing.code());
    }

    // ---------- 彻底删除 / 清空 / 到期清理（降级存储端点级：502 与不阻断） ----------

    @Test
    @DisplayName("彻底删：降级存储 502；非属主/不存在 404（隐私口径先于存储检查）")
    void purgeOnePermissionAndDegradedStorage() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/purge.jpg", null);
        String foreign = seedPhoto("u2", "photos/u2/purge.jpg", null);
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u1");
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", foreign), null, "u2");

        ApiException degraded = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/vision/trash/{photoId}", Map.of("photoId", pid), null, "u1"));
        assertEquals(ErrorCode.EXTERNAL, degraded.code(), "降级存储彻底删 502");
        assertEquals(502, degraded.httpStatus());
        ApiException notOwner = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/vision/trash/{photoId}", Map.of("photoId", pid), null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, notOwner.code(), "非属主=不存在（404 不泄露归属）");
        ApiException missing = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/vision/trash/{photoId}", Map.of("photoId", "ghost"), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());
        assertNotNull(data.mapper(PhotoMapper.class).findById(pid), "502 后行仍在（未部分删除）");
    }

    @Test
    @DisplayName("清空回收站：降级存储 502 且无部分删除；成功路径见 VisionTrashServiceTest")
    void purgeAllDegradedStorage() throws Exception {
        String pid = seedPhoto("u1", "photos/u1/empty.jpg", null);
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u1");
        ApiException degraded = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/vision/trash", Map.of(), null, "u1"));
        assertEquals(ErrorCode.EXTERNAL, degraded.code());
        assertNotNull(data.mapper(PhotoTrashMapper.class).findTrashed(pid), "失败后仍在回收站");
    }

    @Test
    @DisplayName("到期清理：仅到期项参与（未到期不动）；降级存储逐张失败计数、不清空列表")
    @SuppressWarnings("unchecked")
    void purgeExpiredBoundaryAndDegraded() throws Exception {
        String expired = seedPhoto("u1", "photos/u1/exp.jpg", null);
        String fresh = seedPhoto("u1", "photos/u1/fresh.jpg", null);
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", expired), null, "u1");
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", fresh), null, "u1");
        // 把 expired 拨到到期（purge_after 过去时）；fresh 保持 +30d（手工 UPDATE 保证时点确定性）
        try (Connection conn = data.dataSource().getConnection();
             var stmt = conn.prepareStatement("UPDATE vision_photo SET deleted_at = ?, purge_after = ? WHERE id = ?")) {
            LocalDateTime past = LocalDateTime.now().minusDays(31);
            stmt.setObject(1, past);
            stmt.setObject(2, LocalDateTime.now().minusHours(1));
            stmt.setString(3, expired);
            stmt.executeUpdate();
        }

        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) invoke(
                "POST", "/api/vision/trash/purge-expired", Map.of(), null, "u1").response();
        assertEquals(200, res.status());
        Map<String, Object> body = (Map<String, Object>) res.body();
        assertEquals(0, ((Number) body.get("purgedCount")).intValue(), "降级存储：清理失败不谎报成功");
        assertEquals(1, ((Number) body.get("failedCount")).intValue(), "仅到期项参与清理");
        assertNotNull(data.mapper(PhotoMapper.class).findById(expired), "失败后行保留（不孤儿化）");

        // GET /trash 惰性清理同口径：失败不阻断列表
        VisionTestExchange.CapturedResponse list = (VisionTestExchange.CapturedResponse) invoke(
                "GET", "/api/vision/trash", Map.of(), null, "u1").response();
        assertEquals(200, list.status());
        assertEquals(2L, ((Number) ((Map<String, Object>) list.body()).get("total")).longValue());
    }

    // ---------- 上传去重不遮蔽（行为变更） ----------

    @Test
    @DisplayName("误删后重传同文件：新建照片而非返回回收站行（去重排除已删）")
    void reuploadAfterTrashCreatesNew() throws Exception {
        Map<String, byte[]> written = new HashMap<>();
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        java.awt.image.BufferedImage img = new java.awt.image.BufferedImage(4, 4, java.awt.image.BufferedImage.TYPE_INT_RGB);
        java.io.ByteArrayOutputStream bos = new java.io.ByteArrayOutputStream();
        javax.imageio.ImageIO.write(img, "png", bos);
        byte[] png = bos.toByteArray();
        String gid = galleryOf("u1");
        Photo first = up.upload("same.png", png, "u1", gid);
        Photo again = up.upload("same.png", png, "u1", gid);
        assertEquals(first.getId(), again.getId(), "删除前去重照常");
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", first.getId()), null, "u1");
        Photo afterTrash = up.upload("same.png", png, "u1", gid);
        assertFalse(first.getId().equals(afterTrash.getId()), "删除后重传新建（不被回收站行遮蔽）");
        assertNull(data.mapper(PhotoMapper.class).findById(afterTrash.getId()).getDeletedAt());
    }

    // ---------- 迁移落地实证 ----------

    @Test
    @DisplayName("V11 迁移真实跑过：H2 中软删两列存在且 Flyway 历史含版本 11")
    void migrationV11Applied() throws Exception {
        try (Connection conn = data.dataSource().getConnection();
             var rs = conn.getMetaData().getColumns(null, null, "VISION_PHOTO", null)) {
            Set<String> cols = new java.util.HashSet<>();
            while (rs.next()) {
                cols.add(rs.getString("COLUMN_NAME"));
            }
            assertTrue(cols.contains("DELETED_AT"), "deleted_at 列存在");
            assertTrue(cols.contains("PURGE_AFTER"), "purge_after 列存在");
        }
        try (Connection conn = data.dataSource().getConnection();
             var stmt = conn.createStatement();
             var rs = stmt.executeQuery("SELECT COUNT(*) FROM \"" + VisionH2DataAccess.HISTORY_TABLE + "\" WHERE \"version\" = '11'")) {
            assertTrue(rs.next());
            assertEquals(1, rs.getInt(1), "Flyway 历史含 V11");
        }
    }

    @Test
    @DisplayName("COM-05 B3：软删端点经 Ctx 事件总线发 TrashCreated（actor=请求用户，ownerId=属主）")
    void softDeleteEndpointEmitsTrashCreated() throws Exception {
        List<ServerEvent> busEvents = new ArrayList<>();
        EventBus fakeBus = new EventBus() {
            @Override
            public <E extends ServerEvent> void publish(E event) {
                busEvents.add(event);
            }

            @Override
            public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, java.util.function.Consumer<E> listener) {
                return () -> { };
            }
        };
        // 同一路由表重登记（events 总线注入）：VisionTestRouter 按 method+path 覆盖，无重复路由副作用
        VisionEndpoints.register(router, new VisionEndpoints.Ctx(data, VisionConfig.empty(),
                VisionStorage.degraded(VisionConfig.empty()), null, null, null,
                new VisionTestAuthService(), fakeBus, null));
        String pid = seedPhoto("u1", "photos/u1/evt.jpg", null);
        invoke("DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", pid), null, "u1");
        ServerEvent.TrashCreated created = busEvents.stream()
                .filter(x -> x instanceof ServerEvent.TrashCreated)
                .map(x -> (ServerEvent.TrashCreated) x).findFirst().orElseThrow();
        assertEquals("vision", created.domain());
        assertEquals(pid, created.itemId());
        assertEquals("u1", created.ownerId());
        assertEquals("u1", created.actorUserId(), "actor=DELETE 请求者");
        assertNotNull(created.purgeAfter());
    }

    /** 批量还原请求体构造（避免手写转义）：{"photoIds":["id1","id2",...]}。 */
    private static String idsJson(String... ids) {
        StringBuilder sb = new StringBuilder("{\"photoIds\":[");
        for (int i = 0; i < ids.length; i++) {
            if (i > 0) {
                sb.append(',');
            }
            sb.append('"').append(ids[i]).append('"');
        }
        return sb.append("]}").toString();
    }
    /** 亚秒级相等（H2 微秒舍入容忍）：|差| < 1ms 视为同一时点。 */
    private static boolean subSecondSame(LocalDateTime a, LocalDateTime b) {
        return Math.abs(java.time.Duration.between(a, b).toMillis()) < 1;
    }

    // ---------- 夹具 ----------

    private String seedPhoto(String userId, String objectKey, LocalDateTime takenAt) {
        String gid = VisionGuard.resolveGalleryId(data, null, userId, "photos/");
        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId);
        p.setObjectKey(objectKey);
        p.setGalleryId(gid);
        p.setFormat("jpg");
        p.setFileSize(1024L);
        p.setTakenAt(takenAt == null ? LocalDateTime.now() : takenAt);
        p.setCreatedAt(LocalDateTime.now());
        data.mapper(PhotoMapper.class).insert(p);
        return p.getId();
    }

    private String galleryOf(String userId) {
        return VisionGuard.resolveGalleryId(data, null, userId, "photos/");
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

    private Category insertCategory(String galleryId, String name) {
        Category cat = new Category();
        cat.setId(UUID.randomUUID().toString());
        cat.setGalleryId(galleryId);
        cat.setUserId("u1");
        cat.setName(name);
        cat.setCreatedAt(LocalDateTime.now());
        data.mapper(CategoryMapper.class).insert(cat);
        return cat;
    }

    private Tag insertTag(String galleryId, String name) {
        Tag tag = new Tag();
        tag.setId(UUID.randomUUID().toString());
        tag.setGalleryId(galleryId);
        tag.setName(name);
        tag.setCreatedAt(LocalDateTime.now());
        data.mapper(TagMapper.class).insert(tag);
        return tag;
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

    /** 时间线中该照片是否出现（无筛选路径）。 */
    @SuppressWarnings("unchecked")
    private int timelineItems(String userId, String photoId) throws Exception {
        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) invoke(
                "GET", "/api/vision/photos", Map.of(), null, userId).response();
        assertEquals(200, res.status());
        List<Photo> items = (List<Photo>) ((Map<String, Object>) res.body()).get("items");
        return (int) items.stream().filter(p -> photoId.equals(p.getId())).count();
    }

    /** 筛选时间线（q 关键词路径）中该照片是否出现。 */
    @SuppressWarnings("unchecked")
    private int timelineFiltered(String userId, String q, String photoId) throws Exception {
        VisionTestExchange.CapturedResponse res = (VisionTestExchange.CapturedResponse) invokeWithQuery(
                "GET", "/api/vision/photos", "q=" + java.net.URLEncoder.encode(q, java.nio.charset.StandardCharsets.UTF_8), null, userId).response();
        assertEquals(200, res.status());
        List<Photo> items = (List<Photo>) ((Map<String, Object>) res.body()).get("items");
        return (int) items.stream().filter(p -> photoId.equals(p.getId())).count();
    }

    /** 捕获响应体（HttpResponse 接口无 body()，仅 CapturedResponse 有——统一从这里取）。 */
    private static Object bodyOf(HttpExchange exchange) {
        return ((VisionTestExchange.CapturedResponse) exchange.response()).body();
    }
    private HttpExchange invoke(String method, String path, Map<String, String> pathVars,
                                String body, String userId) throws Exception {
        return invokeWithHeader(method, path, pathVars, body, userId, null, null);
    }

    private HttpExchange invokeWithQuery(String method, String path, String query,
                                         String body, String userId) throws Exception {
        VisionTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        VisionTestExchange exchange = new VisionTestExchange(method, path, query, Map.of(), body);
        exchange.attr(VisionGuard.PRINCIPAL_ATTR, new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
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
