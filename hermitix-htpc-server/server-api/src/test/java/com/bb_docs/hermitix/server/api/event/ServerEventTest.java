package com.bb_docs.hermitix.server.api.event;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.Arrays;
import java.util.List;
import java.util.Set;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.*;

/**
 * COM-05 B0：sealed 接口扩展 3 事件（TrashCreated/TrashPurgeSoon/PurgeCompleted）的形态契约。
 *
 * <p>覆盖：record 访问器、schemaVersion 默认 1（消费方版本防护口径）、sealed permits 封闭集合
 * （13=10 既有+3 新增；getPermittedSubclasses 内省与 record 嵌套类一致）。总线级异步派发由
 * server-host ManagedEventBusTest 回归覆盖（类型分发机制零改动）；消费侧见 notification 插件测试。 */
class ServerEventTest {

    private static final Instant AT = Instant.parse("2026-12-16T04:00:00Z");

    @Test
    @DisplayName("TrashCreated：访问器全量 + schemaVersion 默认 1")
    void trashCreatedShape() {
        ServerEvent.TrashCreated event = new ServerEvent.TrashCreated(
                "vision", "photo-1", "u1", AT.plusSeconds(86400 * 30), "u1", AT);
        assertEquals("vision", event.domain());
        assertEquals("photo-1", event.itemId());
        assertEquals("u1", event.ownerId());
        assertEquals(AT.plusSeconds(86400 * 30), event.purgeAfter());
        assertEquals("u1", event.actorUserId());
        assertEquals(AT, event.occurredAt());
        assertEquals(1, event.schemaVersion(), "schemaVersion 默认 1（ManagedEventBus 版本防护口径）");
    }

    @Test
    @DisplayName("TrashPurgeSoon：访问器全量（G5 主路径事件）")
    void trashPurgeSoonShape() {
        ServerEvent.TrashPurgeSoon event = new ServerEvent.TrashPurgeSoon("docs", "doc-9", "u2", AT, AT);
        assertEquals("docs", event.domain());
        assertEquals("doc-9", event.itemId());
        assertEquals("u2", event.ownerId());
        assertEquals(AT, event.purgeAfter());
        assertEquals(AT, event.occurredAt());
        assertEquals(1, event.schemaVersion());
    }

    @Test
    @DisplayName("PurgeCompleted：计数+id 列表+路由用户；空批次合法")
    void purgeCompletedShape() {
        ServerEvent.PurgeCompleted event = new ServerEvent.PurgeCompleted(
                "storage", 2, List.of("r1", "r2"), "u1", AT);
        assertEquals("storage", event.domain());
        assertEquals(2, event.purgedCount());
        assertEquals(List.of("r1", "r2"), event.itemIds());
        assertEquals("u1", event.actorUserId());
        assertEquals(1, event.schemaVersion());
        assertDoesNotThrow(() -> new ServerEvent.PurgeCompleted("vision", 0, List.of(), "system", AT),
                "空清理批次合法（是否落通知由消费方决定）");
    }

    @Test
    @DisplayName("sealed permits 封闭集合=13（10 既有 + 3 新增；getPermittedSubclasses 内省一致）")
    void sealedPermitsExhaustive() {
        Set<Class<?>> records = Arrays.stream(ServerEvent.class.getClasses())
                .filter(c -> ServerEvent.class.isAssignableFrom(c) && c.isRecord())
                .collect(Collectors.toSet());
        assertEquals(13, records.size(),
                "sealed 事件封闭集合应为 13（UserLoggedIn/PluginStarted/PluginStopped/ConfigChanged/"
                        + "MediaUploaded/PhotoDeleted/GalleryDeleted/TagDeleted/AlbumDeleted/AlbumPasswordChanged/"
                        + "TrashCreated/TrashPurgeSoon/PurgeCompleted）");
        Set<Class<?>> permits = Arrays.stream(ServerEvent.class.getPermittedSubclasses())
                .collect(Collectors.toSet());
        assertEquals(records, permits, "permits 声明必须与 record 集合一致（sealed 扩展须同步登记）");
        assertTrue(records.contains(ServerEvent.TrashCreated.class));
        assertTrue(records.contains(ServerEvent.TrashPurgeSoon.class));
        assertTrue(records.contains(ServerEvent.PurgeCompleted.class));
    }
}
