package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.server.api.event.ServerEvent;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 事件→通知映射表纯函数测试（设计 §5.2 映射 10 行 + §5.3 降噪规则的映射侧落地）。
 * 落库/聚合行为见 NotificationStoreTest；端点契约见 NotificationEndpointsTest。
 */
class NotificationMappingTest {

    private static final Instant AT = Instant.parse("2026-12-16T04:00:00Z");

    @Test
    @DisplayName("TrashCreated：info/vision 域/按天聚合键/保留天数取事件 purgeAfter/渲染带 count")
    void trashCreatedMapping() {
        NotificationMapping.Draft draft = NotificationMapping.from(new ServerEvent.TrashCreated(
                "vision", "p1", "u1", AT.plusSeconds(86400 * 30 + 3600), "u1", AT));
        assertNotNull(draft);
        assertEquals("u1", draft.userId(), "路由目标=ownerId");
        assertEquals("info", draft.severity());
        assertEquals("vision", draft.category());
        assertEquals("TrashCreated", draft.eventType());
        assertEquals("vision:trash:" + NotificationMapping.dayKey(AT), draft.dedupKey());
        assertEquals(NotificationMapping.Merge.INCREMENT, draft.merge());
        String title = draft.titleRenderer().apply(3);
        assertTrue(title.startsWith("3 项已入回收站"), "聚合渲染带 count: " + title);
        assertTrue(title.contains("31 天后清理"), "保留天数向上取整=31: " + title);
        assertEquals("p1", draft.payload().get("itemId"));
        assertEquals(AT.plusSeconds(86400 * 30 + 3600).toString(), draft.payload().get("purgeAfter"));
        assertEquals(31, draft.payload().get("retentionDays"));
    }

    @Test
    @DisplayName("TrashCreated：ownerId 空 → 丢弃（无路由目标不打扰）")
    void trashCreatedBlankOwnerDropped() {
        assertNull(NotificationMapping.from(new ServerEvent.TrashCreated("docs", "d1", null, AT, null, AT)));
        assertNull(NotificationMapping.from(new ServerEvent.TrashCreated("docs", "d1", "  ", AT, "u1", AT)));
    }

    @Test
    @DisplayName("TrashPurgeSoon：normal/G5 主路径/聚合键按清理日（非预警日）防重")
    void trashPurgeSoonMapping() {
        Instant purgeAfter = Instant.parse("2026-12-17T04:00:00Z");
        NotificationMapping.Draft draft = NotificationMapping.from(new ServerEvent.TrashPurgeSoon(
                "vision", "p1", "u1", purgeAfter, AT));
        assertNotNull(draft);
        assertEquals("normal", draft.severity(), "G5 主路径=normal（入列表）");
        assertEquals("u1", draft.userId());
        assertEquals("vision:purge-soon:20261217", draft.dedupKey(), "键按清理日（UTC 日界）");
        String title = draft.titleRenderer().apply(2);
        assertTrue(title.contains("2 项"), title);
        assertTrue(title.contains("明日将清理"), title);
    }

    @Test
    @DisplayName("PurgeCompleted：AUTHORITATIVE_COUNT/payload 带 count+items；空批次丢弃")
    void purgeCompletedMapping() {
        NotificationMapping.Draft draft = NotificationMapping.from(new ServerEvent.PurgeCompleted(
                "storage", 2, List.of("r1", "r2"), "u1", AT));
        assertNotNull(draft);
        assertEquals("normal", draft.severity());
        assertEquals("storage", draft.category());
        assertEquals("storage:purge:" + NotificationMapping.dayKey(AT), draft.dedupKey());
        assertEquals(NotificationMapping.Merge.AUTHORITATIVE_COUNT, draft.merge());
        assertEquals(2, draft.payload().get("count"));
        assertEquals(List.of("r1", "r2"), draft.payload().get("items"));
        assertNull(NotificationMapping.from(new ServerEvent.PurgeCompleted("vision", 0, List.of(), "u1", AT)),
                "空批次不打扰");
        assertNull(NotificationMapping.from(new ServerEvent.PurgeCompleted("vision", 3, List.of("a"), null, AT)),
                "无路由用户丢弃");
    }

    @Test
    @DisplayName("PurgeCompleted：items 超 100 截断 + truncated 标记")
    void purgeCompletedItemCap() {
        List<String> many = java.util.stream.IntStream.rangeClosed(1, 150)
                .mapToObj(i -> "id-" + i).toList();
        NotificationMapping.Draft draft = NotificationMapping.from(new ServerEvent.PurgeCompleted(
                "docs", 150, many, "u1", AT));
        assertNotNull(draft);
        assertEquals(100, ((List<?>) draft.payload().get("items")).size());
        assertEquals(Boolean.TRUE, draft.payload().get("truncated"));
    }

    @Test
    @DisplayName("PhotoDeleted：actor=system 丢弃（通知侧不跨域读表）；本人 → vision:purge 键")
    void photoDeletedMapping() {
        assertNull(NotificationMapping.from(new ServerEvent.PhotoDeleted("p1", "system", AT)));
        NotificationMapping.Draft draft = NotificationMapping.from(new ServerEvent.PhotoDeleted("p1", "u1", AT));
        assertNotNull(draft);
        assertEquals("normal", draft.severity());
        assertEquals("vision:purge:" + NotificationMapping.dayKey(AT), draft.dedupKey());
        assertEquals("u1", draft.userId());
        assertEquals("1 项已彻底删除", draft.titleRenderer().apply(1));
        assertEquals("5 项已彻底删除", draft.titleRenderer().apply(5));
    }

    @Test
    @DisplayName("Gallery/Tag/AlbumDeleted：normal+各自标题+不聚合")
    void structuralDeleteMappings() {
        NotificationMapping.Draft gallery = NotificationMapping.from(new ServerEvent.GalleryDeleted("g1", "u1", AT));
        assertEquals("图库已删除", gallery.titleRenderer().apply(1));
        assertEquals("normal", gallery.severity());
        assertNull(gallery.dedupKey(), "低频独立动作不聚合");
        assertEquals("g1", gallery.payload().get("galleryId"));
        NotificationMapping.Draft tag = NotificationMapping.from(new ServerEvent.TagDeleted("t1", "u1", AT));
        assertEquals("标签已删除", tag.titleRenderer().apply(1));
        NotificationMapping.Draft album = NotificationMapping.from(new ServerEvent.AlbumDeleted("a1", "u1", AT));
        assertEquals("相册已删除", album.titleRenderer().apply(1));
    }

    @Test
    @DisplayName("AlbumPasswordChanged：设/改=info「相册已加密」；取消=normal「相册密码已取消」（解除保护上调）")
    void albumPasswordMapping() {
        NotificationMapping.Draft on = NotificationMapping.from(new ServerEvent.AlbumPasswordChanged("a1", "u1", true, AT));
        assertEquals("info", on.severity());
        assertEquals("相册已加密", on.titleRenderer().apply(1));
        assertEquals(Boolean.TRUE, on.payload().get("enabled"));
        NotificationMapping.Draft off = NotificationMapping.from(new ServerEvent.AlbumPasswordChanged("a1", "u1", false, AT));
        assertEquals("normal", off.severity());
        assertEquals("相册密码已取消", off.titleRenderer().apply(1));
    }

    @Test
    @DisplayName("UserLoggedIn：album: 前缀过滤（相册解锁复用登录）；正常登录 info 入库")
    void userLoggedInMapping() {
        assertNull(NotificationMapping.from(new ServerEvent.UserLoggedIn("u1", "album:abc", AT)),
                "相册解锁不是真实登录");
        NotificationMapping.Draft draft = NotificationMapping.from(new ServerEvent.UserLoggedIn("u1", "tv-cc", AT));
        assertNotNull(draft);
        assertEquals("info", draft.severity());
        assertEquals("新设备登录", draft.titleRenderer().apply(1));
        assertEquals("system", draft.category());
        assertEquals("tv-cc", draft.payload().get("device"));
    }

    @Test
    @DisplayName("MediaUploaded：info/media 域/按天聚合/单复数渲染")
    void mediaUploadedMapping() {
        NotificationMapping.Draft draft = NotificationMapping.from(new ServerEvent.MediaUploaded("media/a.mp4", 1024, "u1", AT));
        assertNotNull(draft);
        assertEquals("info", draft.severity());
        assertEquals("media", draft.category());
        assertEquals("media:upload:" + NotificationMapping.dayKey(AT), draft.dedupKey());
        assertEquals("媒体上传完成", draft.titleRenderer().apply(1));
        assertEquals("3 个媒体上传完成", draft.titleRenderer().apply(3));
        assertEquals(1024L, ((Number) draft.payload().get("size")).longValue());
    }

    @Test
    @DisplayName("retentionDaysOf：整除=天数；不足整天向上取整；缺失/过期=0")
    void retentionDaysRounding() {
        assertEquals(30, NotificationMapping.retentionDaysOf(AT, AT.plusSeconds(86400 * 30)));
        assertEquals(31, NotificationMapping.retentionDaysOf(AT, AT.plusSeconds(86400 * 30 + 1)));
        assertEquals(1, NotificationMapping.retentionDaysOf(AT, AT.plusSeconds(1)));
        assertEquals(0, NotificationMapping.retentionDaysOf(AT, AT));
        assertEquals(0, NotificationMapping.retentionDaysOf(AT, AT.minusSeconds(10)));
        assertEquals(0, NotificationMapping.retentionDaysOf(null, AT));
    }

    @Test
    @DisplayName("降噪规则②白名单语义：info 事件仍产出草案（静默入库=入库不打断，非丢弃）")
    void infoEventsStillProduceDrafts() {
        // critical 打断前台/normal 入列表/info 静默入库（02-卷A4b §5.4）：首版三级都只入库，severity 落字段
        Map<String, String> seen = new java.util.LinkedHashMap<>();
        seen.put("TrashCreated", NotificationMapping.from(new ServerEvent.TrashCreated("vision", "p", "u", AT.plusSeconds(86400), "u", AT)).severity());
        seen.put("UserLoggedIn", NotificationMapping.from(new ServerEvent.UserLoggedIn("u", "d", AT)).severity());
        seen.put("MediaUploaded", NotificationMapping.from(new ServerEvent.MediaUploaded("k", 1, "u", AT)).severity());
        seen.put("AlbumPasswordChanged", NotificationMapping.from(new ServerEvent.AlbumPasswordChanged("a", "u", true, AT)).severity());
        assertEquals("info", seen.get("TrashCreated"));
        assertEquals("info", seen.get("UserLoggedIn"));
        assertEquals("info", seen.get("MediaUploaded"));
        assertEquals("info", seen.get("AlbumPasswordChanged"));
    }
}
