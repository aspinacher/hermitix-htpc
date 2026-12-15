package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.time.Duration;
import java.time.LocalDateTime;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/**
 * COM-05 B3 storage FM 事件接线（服务级，H2+InMemoryFmStore+内存事件替身）：软删发 TrashCreated、
 * 单项彻底删/清空发 PurgeCompleted（操作者路由）、到期清理按 deletedBy 分组发 PurgeCompleted；
 * eventOwner 空（旧调用路径）不发。形态对齐 vision/docs 事件测试先例。
 */
class FmTrashEventTest {

    private final List<ServerEvent> events = new ArrayList<>();

    private EventBus recordingBus() {
        return new EventBus() {
            @Override
            public <E extends ServerEvent> void publish(E event) {
                events.add(event);
            }

            @Override
            public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, java.util.function.Consumer<E> listener) {
                return () -> { };
            }
        };
    }

    @Test
    @DisplayName("软删：TrashCreated（domain=storage/ownerId=eventOwner/actor=FM 口径 actor/purgeAfter=+30d）")
    void softDeleteEmitsTrashCreated() {
        try (FmTestFixture fixture = FmTestFixture.start()) {
            fixture.fm.attachEventBus(recordingBus());
            fixture.store.seed(FmTestFixture.BUCKET, "docs/a.txt", 10, "text/plain");
            Map<String, Object> out = fixture.fm.softDelete("dad", fixture.profileId, FmTestFixture.BUCKET,
                    "docs/a.txt", false, "u1");
            ServerEvent.TrashCreated created = (ServerEvent.TrashCreated) events.stream()
                    .filter(x -> x instanceof ServerEvent.TrashCreated).findFirst().orElseThrow();
            assertEquals("storage", created.domain());
            assertEquals(out.get("id"), created.itemId());
            assertEquals("u1", created.ownerId(), "路由目标=端点解析的 userId");
            assertEquals("dad", created.actorUserId(), "actor=FM 审计口径（username）");
            Duration untilPurge = Duration.between(LocalDateTime.now(),
                    LocalDateTime.ofInstant(created.purgeAfter(), ZoneId.systemDefault()));
            assertTrue(untilPurge.compareTo(Duration.ofDays(29)) >= 0 && untilPurge.compareTo(Duration.ofDays(30)) <= 0,
                    "purgeAfter≈+30d（RETENTION_DAYS）: " + untilPurge);
        }
    }

    @Test
    @DisplayName("eventOwner 空（旧 5 参路径）→ 不发事件（测试/兼容路径静默）")
    void legacyPathStaysSilent() {
        try (FmTestFixture fixture = FmTestFixture.start()) {
            fixture.fm.attachEventBus(recordingBus());
            fixture.store.seed(FmTestFixture.BUCKET, "docs/b.txt", 10, "text/plain");
            fixture.fm.softDelete("dad", fixture.profileId, FmTestFixture.BUCKET, "docs/b.txt", false);
            assertTrue(events.isEmpty(), "无 eventOwner 不发");
        }
    }

    @Test
    @DisplayName("单项彻底删：PurgeCompleted(count=1, actor=eventOwner)")
    void purgeEmitsPurgeCompleted() {
        try (FmTestFixture fixture = FmTestFixture.start()) {
            fixture.fm.attachEventBus(recordingBus());
            fixture.store.seed(FmTestFixture.BUCKET, "docs/c.txt", 10, "text/plain");
            Map<String, Object> trashed = fixture.fm.softDelete("dad", fixture.profileId, FmTestFixture.BUCKET,
                    "docs/c.txt", false, "u1");
            String recycleId = String.valueOf(trashed.get("id"));
            events.clear();
            fixture.fm.purge("dad", fixture.profileId, FmTestFixture.BUCKET, recycleId, true, "u1");
            ServerEvent.PurgeCompleted completed = (ServerEvent.PurgeCompleted) events.stream()
                    .filter(x -> x instanceof ServerEvent.PurgeCompleted).findFirst().orElseThrow();
            assertEquals("storage", completed.domain());
            assertEquals(1, completed.purgedCount());
            assertEquals(List.of(recycleId), completed.itemIds());
            assertEquals("u1", completed.actorUserId());
        }
    }

    @Test
    @DisplayName("清空回收站：PurgeCompleted 按操作者（N 项一批）")
    void emptyTrashEmitsPurgeCompleted() {
        try (FmTestFixture fixture = FmTestFixture.start()) {
            fixture.fm.attachEventBus(recordingBus());
            fixture.store.seed(FmTestFixture.BUCKET, "docs/d1.txt", 10, "text/plain");
            fixture.store.seed(FmTestFixture.BUCKET, "docs/d2.txt", 10, "text/plain");
            fixture.fm.softDelete("dad", fixture.profileId, FmTestFixture.BUCKET, "docs/d1.txt", false, "u1");
            fixture.fm.softDelete("dad", fixture.profileId, FmTestFixture.BUCKET, "docs/d2.txt", false, "u1");
            events.clear();
            Map<String, Object> out = fixture.fm.emptyTrash("dad", fixture.profileId, FmTestFixture.BUCKET, true, "u1");
            assertEquals(2, ((Number) out.get("purgedCount")).intValue());
            ServerEvent.PurgeCompleted completed = (ServerEvent.PurgeCompleted) events.stream()
                    .filter(x -> x instanceof ServerEvent.PurgeCompleted).findFirst().orElseThrow();
            assertEquals(2, completed.purgedCount());
            assertEquals("u1", completed.actorUserId());
        }
    }

    @Test
    @DisplayName("到期清理：按 deletedBy 分组发 PurgeCompleted（系统动作，路由=软删记录的操作者）")
    void purgeExpiredGroupsByDeletedBy() throws Exception {
        try (FmTestFixture fixture = FmTestFixture.start()) {
            fixture.fm.attachEventBus(recordingBus());
            fixture.store.seed(FmTestFixture.BUCKET, "docs/e.txt", 10, "text/plain");
            fixture.store.seed(FmTestFixture.BUCKET, "docs/f.txt", 10, "text/plain");
            Map<String, Object> e = fixture.fm.softDelete("mom", fixture.profileId, FmTestFixture.BUCKET,
                    "docs/e.txt", false, "u2");
            Map<String, Object> f = fixture.fm.softDelete("dad", fixture.profileId, FmTestFixture.BUCKET,
                    "docs/f.txt", false, "u1");
            setPurgeAfter(fixture, String.valueOf(e.get("id")), LocalDateTime.now().minusHours(1));
            setPurgeAfter(fixture, String.valueOf(f.get("id")), LocalDateTime.now().minusHours(1));
            events.clear();
            Map<String, Object> out = fixture.fm.purgeExpired();
            assertEquals(2, ((Number) out.get("purgedCount")).intValue());
            List<ServerEvent.PurgeCompleted> completed = events.stream()
                    .filter(x -> x instanceof ServerEvent.PurgeCompleted)
                    .map(x -> (ServerEvent.PurgeCompleted) x).toList();
            assertEquals(2, completed.size(), "按 deletedBy 分组（mom+dad）");
            ServerEvent.PurgeCompleted momBatch = completed.stream()
                    .filter(x -> x.actorUserId().equals("mom")).findFirst().orElseThrow();
            assertEquals(String.valueOf(e.get("id")), momBatch.itemIds().get(0));
            ServerEvent.PurgeCompleted dadBatch = completed.stream()
                    .filter(x -> x.actorUserId().equals("dad")).findFirst().orElseThrow();
            assertEquals(String.valueOf(f.get("id")), dadBatch.itemIds().get(0));
        }
    }

    private static void setPurgeAfter(FmTestFixture fixture, String recycleId, LocalDateTime purgeAfter) throws Exception {
        try (Connection conn = fixture.data.dataSource().getConnection();
             var stmt = conn.prepareStatement("UPDATE fm_recycle SET purge_after = ? WHERE id = ?")) {
            stmt.setObject(1, purgeAfter);
            stmt.setString(2, recycleId);
            stmt.executeUpdate();
        }
    }
}
