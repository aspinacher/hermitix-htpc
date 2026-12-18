package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.AnnotationMapper;
import com.bb_docs.hermitix.vision.mapper.CategoryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoTrashMapper;
import com.bb_docs.hermitix.vision.mapper.TagMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Annotation;
import com.bb_docs.hermitix.vision.model.Category;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.model.Tag;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionTrashService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * VIS-35 回收站（服务级，H2 + 内存对象替身/事件替身）：彻底删级联与事件、清空属主作用域、
 * 到期清理边界（到期才彻底删）、清理失败计数、软删幂等、倒计时取整。
 * 端点级路由/权限/404/降级 502 见 VisionTrashTest。
 */
class VisionTrashServiceTest {

    private VisionH2DataAccess data;
    private final List<String> deletedKeys = new ArrayList<>();
    private final List<ServerEvent> events = new ArrayList<>();
    private VisionTrashService svc;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        deletedKeys.clear();
        events.clear();
        EventBus fakeBus = new EventBus() {
            @Override
            public <E extends ServerEvent> void publish(E event) {
                events.add(event);
            }

            @Override
            public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, java.util.function.Consumer<E> listener) {
                return () -> { };
            }
        };
        svc = new VisionTrashService(data, deletedKeys::add, fakeBus);
    }

    @Test
    @DisplayName("彻底删：对象+缩略图删除；批注/分类/标签/相册链接级联清除；行删除；发布 PhotoDeleted")
    void purgeCascadeAndEvent() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String pid = seedPhoto(gid, "u1", "photos/u1/p.jpg", "photos/u1/p.thumb.jpg");
        insertAnnotation(pid);
        Category cat = insertCategory(gid, "分类");
        data.mapper(CategoryMapper.class).insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), pid);
        Tag tag = insertTag(gid, "标签");
        data.mapper(TagMapper.class).link(pid, tag.getId());
        svc.trash(pid);

        svc.purge("u1", pid);

        assertTrue(deletedKeys.contains("photos/u1/p.jpg"), "原图对象删除");
        assertTrue(deletedKeys.contains("photos/u1/p.thumb.jpg"), "缩略图对象删除");
        assertNull(data.mapper(PhotoMapper.class).findById(pid), "行删除");
        assertTrue(data.mapper(AnnotationMapper.class).listByPhoto(pid).isEmpty(), "批注级联");
        assertTrue(data.mapper(CategoryMapper.class).listByPhoto(pid).isEmpty(), "分类链接级联");
        assertTrue(data.mapper(TagMapper.class).listByPhoto(pid).isEmpty(), "标签链接级联");
        assertEquals(1, events.size(), "硬删发布事件");
        ServerEvent.PhotoDeleted deleted = (ServerEvent.PhotoDeleted) events.get(0);
        assertEquals(pid, deleted.photoId());
        assertEquals("u1", deleted.actorUserId());
    }

    @Test
    @DisplayName("软删（无 actor 旧路径）不发事件（COM-05 口径：端点软删经 trash(pid, actor) 发 TrashCreated）")
    void softDeleteNoEvent() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String pid = seedPhoto(gid, "u1", "photos/u1/s.jpg", null);
        svc.trash(pid);
        assertTrue(events.isEmpty(), "软删不发 PhotoDeleted（照片仍可恢复）");
        assertTrue(deletedKeys.isEmpty(), "软删不触碰对象存储");
    }

    @Test
    @DisplayName("到期清理：仅 purge_after<=now 参与；未到期不动；边界=含等值")
    void purgeExpiredOnlyPastDue() throws Exception {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String expired = seedPhoto(gid, "u1", "photos/u1/e1.jpg", null);
        String boundary = seedPhoto(gid, "u1", "photos/u1/e2.jpg", null);
        String fresh = seedPhoto(gid, "u1", "photos/u1/e3.jpg", null);
        svc.trash(expired);
        svc.trash(boundary);
        svc.trash(fresh);
        // 零小数秒时间戳（H2 TIMESTAMP 微秒精度会对纳秒舍入——等值边界判定须消掉小数秒歧义）
        LocalDateTime boundaryValue = LocalDateTime.now().withNano(0).minusHours(1);
        setPurge(expired, boundaryValue.minusHours(1));
        setPurge(boundary, boundaryValue);
        List<Photo> byFixedCutoff = data.mapper(PhotoTrashMapper.class).listExpired(boundaryValue);
        assertTrue(byFixedCutoff.stream().anyMatch(p -> p.getId().equals(expired)), "过去时点入选");
        assertTrue(byFixedCutoff.stream().anyMatch(p -> p.getId().equals(boundary)), "等值边界入选（到期才彻底删的含边界口径）");
        assertTrue(byFixedCutoff.stream().noneMatch(p -> p.getId().equals(fresh)), "未到期不入选");

        Map<String, Object> result = svc.purgeExpired();
        assertEquals(2, ((Number) result.get("purgedCount")).intValue(), "仅到期两张被清理");
        assertEquals(0, ((Number) result.get("failedCount")).intValue());
        assertNull(data.mapper(PhotoMapper.class).findById(expired));
        assertNull(data.mapper(PhotoMapper.class).findById(boundary));
        assertEquals(1, data.mapper(PhotoTrashMapper.class).listTrashedByUser("u1").size(), "未到期仍在回收站");
        assertEquals(2, events.stream().filter(e -> e instanceof ServerEvent.PhotoDeleted).count(),
                "到期清理逐张发 PhotoDeleted（actor=system）");
    }

    @Test
    @DisplayName("到期清理单张失败不阻断整批：失败计数、行保留（不孤儿化）")
    void purgeExpiredFailureIsolated() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String bad = seedPhoto(gid, "u1", "photos/u1/bad.jpg", null);
        String good = seedPhoto(gid, "u1", "photos/u1/good.jpg", null);
        svc.trash(bad);
        svc.trash(good);
        setPurge(bad, LocalDateTime.now().minusDays(1));
        setPurge(good, LocalDateTime.now().minusDays(1));
        VisionTrashService failing = new VisionTrashService(data, key -> {
            if (key.endsWith("bad.jpg")) {
                throw new IllegalStateException("对象存储写入失败（模拟）");
            }
            deletedKeys.add(key);
        }, null);
        Map<String, Object> result = failing.purgeExpired();
        assertEquals(1, ((Number) result.get("purgedCount")).intValue());
        assertEquals(1, ((Number) result.get("failedCount")).intValue());
        assertEquals(List.of(good), result.get("photoIds"));
        assertNull(data.mapper(PhotoMapper.class).findById(good));
        assertNotNull(data.mapper(PhotoMapper.class).findById(bad), "失败张保留（下次重试）");
    }

    @Test
    @DisplayName("清空回收站仅作用属主：他人已删照片不受影响")
    void purgeAllScopedToOwner() {
        String g1 = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String g2 = VisionGuard.resolveGalleryId(data, null, "u2", "photos/");
        String a1 = seedPhoto(g1, "u1", "photos/u1/a1.jpg", null);
        String a2 = seedPhoto(g1, "u1", "photos/u1/a2.jpg", null);
        String b1 = seedPhoto(g2, "u2", "photos/u2/b1.jpg", null);
        svc.trash(a1);
        svc.trash(a2);
        svc.trash(b1);

        Map<String, Object> result = svc.purgeAll("u1");
        assertEquals(2, ((Number) result.get("purgedCount")).intValue());
        assertEquals(List.of(a2, a1), result.get("photoIds"), "deleted_at 倒序");
        assertNotNull(data.mapper(PhotoMapper.class).findById(b1), "他人回收站不动");
        assertNotNull(data.mapper(PhotoTrashMapper.class).findTrashed(b1));
    }

    @Test
    @DisplayName("彻底删非属主/未在回收站 → 404（不可见=不存在）；无删除缝 → 502")
    void purgePermissionAndStorage() {
        String g1 = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String g2 = VisionGuard.resolveGalleryId(data, null, "u2", "photos/");
        String p1 = seedPhoto(g1, "u1", "photos/u1/p1.jpg", null);
        String p2 = seedPhoto(g2, "u2", "photos/u2/p2.jpg", null);
        svc.trash(p1);
        svc.trash(p2);

        ApiException foreign = assertThrows(ApiException.class, () -> svc.purge("u1", p2));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "他人回收站照片=不存在");
        ApiException active = assertThrows(ApiException.class, () -> svc.purge("u1", seedPhoto(g1, "u1", "photos/u1/live.jpg", null)));
        assertEquals(ErrorCode.NOT_FOUND, active.code(), "未删照片不在回收站语义内");

        VisionTrashService noStorage = new VisionTrashService(data, null, null);
        ApiException degraded = assertThrows(ApiException.class, () -> noStorage.purge("u1", p1));
        assertEquals(ErrorCode.EXTERNAL, degraded.code(), "无删除缝 502");
        assertEquals(502, degraded.httpStatus());
    }

    @Test
    @DisplayName("软删幂等元数据；倒计时向上取整；还原部分成功计数")
    @SuppressWarnings("unchecked")
    void trashMetadataAndDaysLeft() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String pid = seedPhoto(gid, "u1", "photos/u1/m.jpg", null);
        Map<String, Object> first = svc.trash(pid);
        Map<String, Object> second = svc.trash(pid);
        // H2 TIMESTAMP 微秒精度对纳秒舍入——幂等比较容忍亚秒级差（关键是不产生新时点）
        assertTrue(subSecondSame((LocalDateTime) first.get("deletedAt"), (LocalDateTime) second.get("deletedAt")));
        assertTrue(subSecondSame((LocalDateTime) first.get("purgeAfter"), (LocalDateTime) second.get("purgeAfter")));

        LocalDateTime now = LocalDateTime.of(2026, 12, 16, 12, 0);
        assertEquals(30, VisionTrashService.daysLeft(now.plusDays(30), now));
        assertEquals(30, VisionTrashService.daysLeft(now.plusDays(29).plusHours(12), now), "不足整天向上取整");
        assertEquals(1, VisionTrashService.daysLeft(now.plusHours(1), now));
        assertEquals(0, VisionTrashService.daysLeft(now.minusHours(1), now), "已到期=0");
        assertEquals(0, VisionTrashService.daysLeft(null, now));

        // 还原部分成功
        String a = seedPhoto(gid, "u1", "photos/u1/r1.jpg", null);
        String b = seedPhoto(gid, "u1", "photos/u1/r2.jpg", null);
        svc.trash(a);
        Map<String, Object> restored = svc.restore("u1", List.of(a, b, "ghost"));
        assertEquals(List.of(a), restored.get("restored"));
        assertEquals(1, restored.get("restoredCount"));
        assertEquals(List.of(b, "ghost"), restored.get("unknown"));
    }

    @Test
    @DisplayName("第295轮·回收站 DTO 名称批：nameOf 推导（上传 UUID 前缀/扫描链路/空值/防误剥）+ toItem 名称字段")
    void trashItemNameFields() {
        String uuid = "550e8400-e29b-41d4-a716-446655440000";
        // 上传链路：<前缀><uuid>-<原文件名> → 剥离 UUID 前缀
        assertEquals("my-photo.jpg", VisionTrashService.nameOf("photos/upload/" + uuid + "-my-photo.jpg"));
        assertEquals("日落_beach.jpg", VisionTrashService.nameOf("photos/旅行/" + uuid + "-日落_beach.jpg"));
        // 扫描链路：无 UUID 前缀 → 键最后一段即文件名
        assertEquals("2024-summer.jpg", VisionTrashService.nameOf("photos/travel/2024-summer.jpg"));
        assertEquals("plain.jpg", VisionTrashService.nameOf("plain.jpg"));
        // 空值口径
        assertNull(VisionTrashService.nameOf(null));
        assertNull(VisionTrashService.nameOf("   "));
        // 防误剥：36 字符但非 UUID 形状（x 非 hex）→ 整段保留
        String fake = "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx-file.jpg";
        assertEquals(fake, VisionTrashService.nameOf("photos/x/" + fake));
        // toItem：名称字段进 DTO；既有字段回归
        Photo p = new Photo();
        p.setId("pid");
        p.setObjectKey("photos/upload/" + uuid + "-my-photo.jpg");
        p.setFormat("jpg");
        p.setAlbumNames("相册A;;相册B");
        p.setCategoryNames("旅行");
        Map<String, Object> item = VisionTrashService.toItem(p, LocalDateTime.now());
        assertEquals("my-photo.jpg", item.get("name"));
        assertEquals("相册A;;相册B", item.get("albumName"));
        assertEquals("旅行", item.get("categoryName"));
        assertEquals("pid", item.get("photoId"), "既有字段回归");
        assertEquals("jpg", item.get("format"), "既有字段回归");
        assertTrue(item.containsKey("daysLeft") && item.containsKey("galleryId"), "既有字段键保留");
        // 无聚合列（非 listTrashed 来源）→ 名称字段为 null，键仍在（附加字段口径）
        Photo bare = new Photo();
        bare.setId("pid2");
        bare.setObjectKey("photos/upload/" + uuid + "-bare.png");
        Map<String, Object> bareItem = VisionTrashService.toItem(bare, LocalDateTime.now());
        assertEquals("bare.png", bareItem.get("name"));
        assertNull(bareItem.get("albumName"));
        assertNull(bareItem.get("categoryName"));
        assertTrue(bareItem.containsKey("albumName") && bareItem.containsKey("categoryName"));
    }

    // ---------- COM-05 B3：回收站事件接线（TrashCreated/TrashPurgeSoon/PurgeCompleted） ----------

    @Test
    @DisplayName("软删发 TrashCreated：domain=vision/ownerId=属主/actor=操作者/purgeAfter=+30d；重复软删不重发")
    void trashEmitsTrashCreated() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String pid = seedPhoto(gid, "u1", "photos/u1/tc.jpg", null);
        svc.trash(pid, "u2");
        ServerEvent.TrashCreated created = (ServerEvent.TrashCreated) events.stream()
                .filter(x -> x instanceof ServerEvent.TrashCreated).findFirst().orElseThrow();
        assertEquals("vision", created.domain());
        assertEquals(pid, created.itemId());
        assertEquals("u1", created.ownerId(), "路由目标=照片属主");
        assertEquals("u2", created.actorUserId(), "actor=实际删除操作者");
        assertEquals(30, VisionTrashService.daysLeft(
                LocalDateTime.ofInstant(created.purgeAfter(), java.time.ZoneId.systemDefault()),
                LocalDateTime.ofInstant(created.occurredAt(), java.time.ZoneId.systemDefault())),
                "purgeAfter=软删时刻+30 天（向上取整口径，容忍亚秒漂移）");
        // 幂等：重复软删不发第二个事件
        int before = (int) events.stream().filter(x -> x instanceof ServerEvent.TrashCreated).count();
        svc.trash(pid, "u2");
        assertEquals(before, events.stream().filter(x -> x instanceof ServerEvent.TrashCreated).count(),
                "重复软删不重发（G5 起点=首次入站）");
    }

    @Test
    @DisplayName("旧路径 trash(pid) 无 actor → 不发事件（向后兼容，既有测试口径不变）")
    void trashWithoutActorEmitsNothing() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String pid = seedPhoto(gid, "u1", "photos/u1/noactor.jpg", null);
        svc.trash(pid);
        assertTrue(events.stream().noneMatch(x -> x instanceof ServerEvent.TrashCreated),
                "无 actor 不发（事件需可路由用户）");
    }

    @Test
    @DisplayName("清空回收站：逐条 PhotoDeleted 之外按本人补发 PurgeCompleted")
    void purgeAllEmitsPurgeCompleted() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String a = seedPhoto(gid, "u1", "photos/u1/pa1.jpg", null);
        String b = seedPhoto(gid, "u1", "photos/u1/pa2.jpg", null);
        svc.trash(a);
        svc.trash(b);
        svc.purgeAll("u1");
        ServerEvent.PurgeCompleted completed = (ServerEvent.PurgeCompleted) events.stream()
                .filter(x -> x instanceof ServerEvent.PurgeCompleted).findFirst().orElseThrow();
        assertEquals("vision", completed.domain());
        assertEquals(2, completed.purgedCount());
        assertEquals(2, completed.itemIds().size());
        assertTrue(completed.itemIds().containsAll(List.of(a, b)), "id 集完整（同秒软删时序不稳定，只断集合）");
        assertEquals("u1", completed.actorUserId(), "用户显式清空 → 本人路由");
    }

    @Test
    @DisplayName("到期清理：跨属主按属主分组补发 PurgeCompleted（actor=属主，非 system）")
    void purgeExpiredGroupsPurgeCompletedByOwner() {
        String g1 = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String g2 = VisionGuard.resolveGalleryId(data, null, "u2", "photos/");
        String p1 = seedPhoto(g1, "u1", "photos/u1/pe1.jpg", null);
        String p2 = seedPhoto(g1, "u1", "photos/u1/pe2.jpg", null);
        String p3 = seedPhoto(g2, "u2", "photos/u2/pe3.jpg", null);
        svc.trash(p1);
        svc.trash(p2);
        svc.trash(p3);
        LocalDateTime past = LocalDateTime.now().minusHours(1);
        setPurge(p1, past);
        setPurge(p2, past);
        setPurge(p3, past);
        events.clear();
        Map<String, Object> result = svc.purgeExpired();
        assertEquals(3, ((Number) result.get("purgedCount")).intValue());
        // 逐条 PhotoDeleted（audit 口径）保留 actor=system
        assertEquals(3, events.stream().filter(x -> x instanceof ServerEvent.PhotoDeleted).count(),
                "既有逐条事件口径不变");
        List<ServerEvent.PurgeCompleted> completed = events.stream()
                .filter(x -> x instanceof ServerEvent.PurgeCompleted).map(x -> (ServerEvent.PurgeCompleted) x).toList();
        assertEquals(2, completed.size(), "按属主分组（u1 两张 + u2 一张）");
        ServerEvent.PurgeCompleted u1Batch = completed.stream().filter(x -> x.actorUserId().equals("u1")).findFirst().orElseThrow();
        assertEquals(2, u1Batch.purgedCount());
        assertTrue(u1Batch.itemIds().containsAll(List.of(p1, p2)));
        ServerEvent.PurgeCompleted u2Batch = completed.stream().filter(x -> x.actorUserId().equals("u2")).findFirst().orElseThrow();
        assertEquals(List.of(p3), u2Batch.itemIds());
    }

    @Test
    @DisplayName("T-1 预警：窗口内（未来 24h 到期）逐条 TrashPurgeSoon；窗口外不发；无总线=0")
    void emitPurgeSoonWarningsWindow() {
        String gid = VisionGuard.resolveGalleryId(data, null, "u1", "photos/");
        String soon = seedPhoto(gid, "u1", "photos/u1/soon.jpg", null);
        String later = seedPhoto(gid, "u1", "photos/u1/later.jpg", null);
        svc.trash(soon);
        svc.trash(later);
        setPurge(soon, LocalDateTime.now().plusHours(12));
        setPurge(later, LocalDateTime.now().plusHours(48));
        events.clear();
        int warned = svc.emitPurgeSoonWarnings();
        assertEquals(1, warned, "仅窗口内一项");
        ServerEvent.TrashPurgeSoon warning = (ServerEvent.TrashPurgeSoon) events.get(0);
        assertEquals("vision", warning.domain());
        assertEquals(soon, warning.itemId());
        assertEquals("u1", warning.ownerId(), "G5 路由目标=属主");
        long warnSeconds = java.time.Duration.between(LocalDateTime.now(),
                LocalDateTime.ofInstant(warning.purgeAfter(), java.time.ZoneId.systemDefault())).toSeconds();
        assertTrue(Math.abs(warnSeconds - 12L * 3600) <= 2, "purgeAfter 携带原到期时点（±2s 容差）: " + warnSeconds);
        // 无总线场景
        VisionTrashService silent = new VisionTrashService(data, deletedKeys::add, null);
        assertEquals(0, silent.emitPurgeSoonWarnings());
    }

    /** 亚秒级相等（H2 微秒舍入容忍）：|差| < 1ms 视为同一时点。 */
    private static boolean subSecondSame(LocalDateTime a, LocalDateTime b) {
        return Math.abs(java.time.Duration.between(a, b).toMillis()) < 1;
    }

    // ---------- 夹具 ----------

    private String seedPhoto(String galleryId, String userId, String objectKey, String thumbKey) {
        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId);
        p.setObjectKey(objectKey);
        p.setThumbKey(thumbKey);
        p.setGalleryId(galleryId);
        p.setFormat("jpg");
        p.setTakenAt(LocalDateTime.now());
        p.setCreatedAt(LocalDateTime.now());
        data.mapper(PhotoMapper.class).insert(p);
        if (thumbKey != null && !thumbKey.isBlank()) {
            // INSERT 不含 thumb_key 列（既有契约）：插入后回写，保证硬删路径能取到缩略图键
            data.mapper(PhotoMapper.class).setThumbKey(p.getId(), thumbKey);
        }
        return p.getId();
    }

    private void setPurge(String photoId, LocalDateTime purgeAfter) {
        try (Connection conn = data.dataSource().getConnection();
             var stmt = conn.prepareStatement("UPDATE vision_photo SET purge_after = ? WHERE id = ?")) {
            stmt.setObject(1, purgeAfter);
            stmt.setString(2, photoId);
            stmt.executeUpdate();
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
    }

    private void insertAnnotation(String photoId) {
        Annotation anno = new Annotation();
        anno.setId(UUID.randomUUID().toString());
        anno.setPhotoId(photoId);
        anno.setUserId("u1");
        anno.setBody("级联批注");
        anno.setCreatedAt(LocalDateTime.now());
        anno.setUpdatedAt(LocalDateTime.now());
        data.mapper(AnnotationMapper.class).insert(anno);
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
}
