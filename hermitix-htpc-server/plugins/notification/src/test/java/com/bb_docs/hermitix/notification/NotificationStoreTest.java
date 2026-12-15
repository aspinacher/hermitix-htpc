package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.notification.mapper.NotificationMapper;
import com.bb_docs.hermitix.notification.model.Notification;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.flywaydb.core.api.output.MigrateResult;

import javax.sql.DataSource;
import java.sql.Connection;
import java.time.Instant;
import java.time.LocalDateTime;
import java.time.ZoneId;
import java.util.Comparator;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.*;

/**
 * 通知存储 H2 单测（设计 §7 B1 口径）：落库/聚合/清理正反 + 上限 + 已读幂等 + 用户隔离。
 * 夹具=vision XxxH2DataAccess 同款（H2 MODE=MySQL + 生产 mapper XML + Flyway 真实迁移）。
 */
class NotificationStoreTest {

    private static final Instant AT = Instant.parse("2026-12-16T04:00:00Z");
    private static final LocalDateTime AT_LOCAL = LocalDateTime.ofInstant(AT, ZoneId.systemDefault());

    private NotificationH2DataAccess data;
    private NotificationStore store;

    @BeforeEach
    void setUp() {
        data = NotificationH2DataAccess.start();
        data.migrate(List.of(NotificationH2DataAccess.MIGRATION_LOCATION), NotificationH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(NotificationMapper.class));
        data.assertMappersRegistered(List.of(NotificationMapper.class));
        store = new NotificationStore(data, NotificationConfig.empty());
    }

    private Notification deliverTrash(String userId, String itemId, Instant at) {
        return store.deliver(NotificationMapping.from(new ServerEvent.TrashCreated("vision", itemId, userId,
                at.plusSeconds(86400 * 30), userId, at)));
    }

    @Test
    @DisplayName("直插：全字段落库 + expires_at=occurred_at+保留期 90 天 + 未读")
    void insertFullRow() {
        Notification row = deliverTrash("u1", "p1", AT);
        assertNotNull(row);
        assertEquals("u1", row.userId());
        assertEquals("info", row.severity());
        assertEquals("vision", row.category());
        assertEquals("TrashCreated", row.eventType());
        assertEquals("1 项已入回收站，30 天后清理", row.title());
        assertEquals("vision:trash:20261216", row.dedupKey());
        assertNull(row.readAt());
        Map<String, Object> payload = NotificationStore.parsePayload(row.payloadJson());
        assertEquals(1, payload.get("count"));
        assertEquals("p1", payload.get("itemId"));
        // 保留期：默认 90 天（事件自带 30 天回收期不混淆——设计 §3.3 通知保留期）
        assertEquals(AT_LOCAL.plusDays(90), row.expiresAt(), "expires_at=occurred_at+90d");
        assertEquals(1, store.unreadCount("u1"));
    }

    @Test
    @DisplayName("聚合：同 user+key 10 分钟窗口内 → 一行 count 累加 + 重渲染 + payload 取最新")
    void aggregateWithinWindow() {
        deliverTrash("u1", "p1", AT);
        deliverTrash("u1", "p2", AT.plusSeconds(60));
        List<Notification> rows = allRows("u1");
        assertEquals(1, rows.size(), "窗口内聚合不新增行");
        Notification row = rows.get(0);
        Map<String, Object> payload = NotificationStore.parsePayload(row.payloadJson());
        assertEquals(2, payload.get("count"));
        assertEquals("2 项已入回收站，30 天后清理", row.title());
        assertEquals("p2", payload.get("itemId"), "payload 取最新事件参数");
        assertNull(row.readAt());
    }

    @Test
    @DisplayName("聚合：窗口外（occurred_at 拨到窗口起点前）→ 新起一行")
    void newRowOutsideWindow() throws Exception {
        deliverTrash("u1", "p1", AT);
        // 确定性：把首行 occurred_at 拨到首事件时刻前 20 分钟（窗口=10 分钟 → 必在窗外），不依赖墙钟
        setOccurredAt("u1", AT_LOCAL.minusMinutes(20));
        deliverTrash("u1", "p2", AT.plusSeconds(60));
        assertEquals(2, allRows("u1").size(), "超窗新行（同日键也另起——窗口语义）");
    }

    @Test
    @DisplayName("聚合复活：已读行再遇同键事件 → 重新未读（新活动=新未读）")
    void aggregationRevivesReadRow() {
        deliverTrash("u1", "p1", AT);
        long id = allRows("u1").get(0).id();
        assertTrue(store.markRead("u1", id));
        assertEquals(0, store.unreadCount("u1"));
        deliverTrash("u1", "p2", AT.plusSeconds(60));
        assertEquals(1, store.unreadCount("u1"), "聚合复活为未读");
        assertEquals(1, allRows("u1").size());
    }

    @Test
    @DisplayName("purge 家族收编：PhotoDeleted×2 + PurgeCompleted(3) → 一行 count=3")
    void purgeFamilyConverges() {
        store.deliver(NotificationMapping.from(new ServerEvent.PhotoDeleted("p1", "u1", AT)));
        store.deliver(NotificationMapping.from(new ServerEvent.PhotoDeleted("p2", "u1", AT.plusSeconds(1))));
        store.deliver(NotificationMapping.from(new ServerEvent.PurgeCompleted("vision", 3, List.of("p1", "p2", "p3"), "u1", AT.plusSeconds(2))));
        List<Notification> rows = allRows("u1");
        assertEquals(1, rows.size(), "同键收编为一行");
        Map<String, Object> payload = NotificationStore.parsePayload(rows.get(0).payloadJson());
        assertEquals(3, payload.get("count"), "清理完成计数权威");
        assertEquals("purge-completed", payload.get("source"));
        assertEquals("3 项已彻底删除", rows.get(0).title());
    }

    @Test
    @DisplayName("purge 家族收编（反序）：PurgeCompleted(3) 先到 → 后到 PhotoDeleted 不重复计数")
    void purgeFamilyConvergesReverseOrder() {
        store.deliver(NotificationMapping.from(new ServerEvent.PurgeCompleted("vision", 3, List.of("p1", "p2", "p3"), "u1", AT)));
        store.deliver(NotificationMapping.from(new ServerEvent.PhotoDeleted("p1", "u1", AT.plusSeconds(1))));
        store.deliver(NotificationMapping.from(new ServerEvent.PhotoDeleted("p2", "u1", AT.plusSeconds(2))));
        List<Notification> rows = allRows("u1");
        assertEquals(1, rows.size());
        Map<String, Object> payload = NotificationStore.parsePayload(rows.get(0).payloadJson());
        assertEquals(3, payload.get("count"), "逐条事件被权威计数收编，不 +1 膨胀");
    }

    @Test
    @DisplayName("purge 家族收编：PhotoDeleted×5 先到 + PurgeCompleted(5) → count=5 而非 6")
    void purgeCompletedOverridesInflatedCount() {
        for (int i = 0; i < 5; i++) {
            store.deliver(NotificationMapping.from(new ServerEvent.PhotoDeleted("p" + i, "u1", AT.plusSeconds(i))));
        }
        store.deliver(NotificationMapping.from(new ServerEvent.PurgeCompleted("vision", 5, List.of("p0", "p1", "p2", "p3", "p4"), "u1", AT.plusSeconds(9))));
        List<Notification> rows = allRows("u1");
        assertEquals(1, rows.size());
        assertEquals(5, NotificationStore.parsePayload(rows.get(0).payloadJson()).get("count"));
    }

    @Test
    @DisplayName("用户隔离：u2 的行对 u1 不可见（list/markRead/delete 全隔离）")
    void userIsolation() {
        deliverTrash("u1", "p1", AT);
        deliverTrash("u2", "p2", AT);
        List<Notification> u1Rows = allRows("u1");
        assertEquals(1, u1Rows.size());
        long u1Id = u1Rows.get(0).id();
        assertFalse(store.markRead("u2", u1Id), "跨用户已读=不存在");
        assertFalse(store.delete("u2", u1Id), "跨用户删除=不存在");
        Map<String, Object> listing = store.list("u2", false, 1, 20);
        assertEquals(1L, ((Number) listing.get("total")).longValue());
        assertEquals(1, ((List<?>) listing.get("items")).size());
    }

    @Test
    @DisplayName("已读幂等：重复已读均 ok 且不改原 read_at；read-all 只计未读")
    void markReadIdempotent() {
        deliverTrash("u1", "p1", AT);
        deliverTrash("u1", "p2", AT.plusSeconds(86400));
        long id = allRows("u1").get(0).id();
        assertTrue(store.markRead("u1", id));
        LocalDateTime firstReadAt = allRows("u1").get(0).readAt();
        assertNotNull(firstReadAt);
        assertTrue(store.markRead("u1", id), "已读再读仍 ok（幂等）");
        assertEquals(firstReadAt, allRows("u1").get(0).readAt(), "幂等不改原 read_at");
        assertFalse(store.markRead("u1", 999999L), "不存在= false（端点转 404）");
        assertEquals(1, store.markAllRead("u1"), "仅未读行计入 updatedCount");
        assertEquals(0, store.unreadCount("u1"));
        assertEquals(0, store.markAllRead("u1"), "全已读后再清=0");
    }

    @Test
    @DisplayName("列表：分页 + unreadOnly + total/unreadCount + item 形状（设计 §4）")
    @SuppressWarnings("unchecked")
    void listShapeAndPaging() {
        for (int i = 0; i < 5; i++) {
            deliverTrash("u1", "p" + i, AT.plusSeconds(86400L * i));
        }
        List<Notification> rows = allRows("u1");
        rows.sort(Comparator.comparing(Notification::occurredAt));
        store.markRead("u1", rows.get(0).id());
        Map<String, Object> all = store.list("u1", false, 1, 2);
        assertEquals(1L, ((Number) all.get("page")).longValue());
        assertEquals(2, ((Number) all.get("size")).intValue());
        assertEquals(5L, ((Number) all.get("total")).longValue());
        assertEquals(4L, ((Number) all.get("unreadCount")).longValue());
        List<Map<String, Object>> items = (List<Map<String, Object>>) all.get("items");
        assertEquals(2, items.size());
        Map<String, Object> item = items.get(0);
        assertTrue(item.containsKey("id") && item.containsKey("severity") && item.containsKey("category"),
                "item 含设计 §4 字段");
        assertTrue(item.containsKey("eventType") && item.containsKey("title") && item.containsKey("body"),
                "item 含 title/body");
        assertTrue(item.containsKey("payload") && item.containsKey("readAt") && item.containsKey("occurredAt"),
                "item 含 payload/readAt/occurredAt");
        assertTrue(item.get("payload") instanceof Map, "payload 解析为对象");
        Map<String, Object> unreadOnly = store.list("u1", true, 1, 20);
        assertEquals(4, ((List<?>) unreadOnly.get("items")).size(), "unreadOnly 过滤");
        assertEquals(4L, ((Number) unreadOnly.get("unreadCount")).longValue());
        assertEquals(5L, ((Number) unreadOnly.get("total")).longValue(), "total 不受过滤影响");
        Map<String, Object> page2 = store.list("u1", false, 2, 2);
        assertEquals(2, ((List<?>) page2.get("items")).size());
    }

    @Test
    @DisplayName("上限（配置 5 行）：超限先删最旧已读；已读不足才动最旧未读")
    void perUserCap() {
        NotificationConfig capConfig = NotificationConfig.from(Map.of("notification.max-rows-per-user", "5"));
        NotificationStore capped = new NotificationStore(data, capConfig);
        // 6 条不聚合事件（UserLoggedIn 无 dedupKey）灌入 → 上限 5（第 6 条触发清理：无已读 → 删最旧未读）
        for (int i = 0; i < 6; i++) {
            capped.deliver(NotificationMapping.from(new ServerEvent.UserLoggedIn("u1", "dev-" + i, AT.plusSeconds(i))));
        }
        List<Notification> rows = allRows("u1");
        assertEquals(5, rows.size(), "上限内");
        rows.sort(Comparator.comparing(Notification::occurredAt));
        long oldestRead = rows.get(0).id();
        capped.markRead("u1", oldestRead);
        // 再灌一条 → 删最旧已读（而非次旧未读）
        capped.deliver(NotificationMapping.from(new ServerEvent.UserLoggedIn("u1", "dev-new", AT.plusSeconds(100))));
        List<Notification> after = allRows("u1");
        assertEquals(5, after.size());
        assertTrue(after.stream().noneMatch(r -> r.id() != null && r.id() == oldestRead), "最旧已读被删");
        assertTrue(after.stream().anyMatch(r -> r.id() != null && r.id() == rows.get(1).id()), "次旧未读保留（已读优先删）");
    }

    @Test
    @DisplayName("保留期清理：到期行删除；未到期保留；空轮=0")
    void retentionPurge() {
        // 事件时刻拨旧 200 天 → expires_at=occurred_at+90d 已过期
        store.deliver(NotificationMapping.from(new ServerEvent.GalleryDeleted("g-old", "u1", AT.minusSeconds(86400 * 200))));
        store.deliver(NotificationMapping.from(new ServerEvent.GalleryDeleted("g-new", "u1", AT)));
        assertEquals(2, allRows("u1").size());
        int deleted = store.purgeExpiredRetention();
        assertEquals(1, deleted, "仅到期行被清");
        List<Notification> remain = allRows("u1");
        assertEquals(1, remain.size());
        assertTrue(remain.get(0).payloadJson().contains("g-new"), "未到期行保留");
        assertEquals(0, store.purgeExpiredRetention(), "空轮返回 0");
    }

    @Test
    @DisplayName("失败隔离：mapper 异常 → deliver 返回 null 不抛出（不反噬发布方）")
    void failureIsolation() {
        DataAccess failing = new DataAccess() {
            @Override
            public void registerMappers(java.util.Collection<Class<?>> mapperClasses) {
            }

            @Override
            public void assertMappersRegistered(java.util.Collection<Class<?>> declaredMappers) {
            }

            @Override
            public MigrateResult migrate(java.util.Collection<String> locations, String historyTable) {
                throw new UnsupportedOperationException("模拟");
            }

            @Override
            public DataSource dataSource() {
                throw new UnsupportedOperationException("模拟");
            }

            @Override
            public <T> T mapper(Class<T> mapperType) {
                throw new IllegalStateException("数据源已关闭（模拟）");
            }

            @Override
            public void inTx(Runnable body) {
            }

            @Override
            public <T> T inTxReturning(java.util.function.Supplier<T> body) {
                throw new UnsupportedOperationException("模拟");
            }

            @Override
            public void close() {
            }
        };
        NotificationStore doomed = new NotificationStore(failing, NotificationConfig.empty());
        assertNull(doomed.deliver(NotificationMapping.from(new ServerEvent.UserLoggedIn("u1", "d", AT))),
                "落库失败只返回 null（日志已记，不抛出）");
    }

    // ---------- 夹具 ----------

    private List<Notification> allRows(String userId) {
        return data.mapper(NotificationMapper.class).selectPage(userId, false, 0, 500);
    }

    private void setOccurredAt(String userId, LocalDateTime occurredAt) throws Exception {
        try (Connection conn = data.dataSource().getConnection();
             var stmt = conn.prepareStatement("UPDATE notification SET occurred_at = ? WHERE user_id = ?")) {
            stmt.setObject(1, occurredAt);
            stmt.setString(2, userId);
            stmt.executeUpdate();
        }
    }
}
