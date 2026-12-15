package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.docs.service.DocsTrashService;
import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.mapper.DocMapper;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.time.Duration;
import java.time.LocalDateTime;
import java.time.ZoneId;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.*;

/**
 * COM-05 B3 docs 域事件接线（服务级，H2+真实迁移+内存事件替身）：软删发 TrashCreated（G5 起点，
 * 幂等=仅首次）、单项彻底删/清空/到期清理发 PurgeCompleted（到期清理按属主分组）。
 * 形态对齐 VisionTrashServiceTest 先例；端点级行为变更回归见 DocsTrashTest。
 */
class DocsTrashEventTest {

    private static final String SAMPLE_BLOCKS = """
            [{"id":"b1","type":"paragraph","content":[{"type":"text","text":"正文"}]}]
            """;

    private DocsH2DataAccess data;
    private final List<ServerEvent> events = new ArrayList<>();
    private DocsTrashService svc;

    @BeforeEach
    void setUp() {
        data = DocsH2DataAccess.start();
        data.migrate(List.of(DocsH2DataAccess.MIGRATION_LOCATION), DocsH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.docs.mapper.DocsMappers.all());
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
        // 降级存储：块文档路径不触碰对象存储；文档彻底删路径在测试中不走（或断 502 前事件已发的口径不在此）
        svc = DocsTrashService.of(data, DocsStorage.degraded(DocsConfig.empty()), DocsConfig.empty(), fakeBus);
    }

    @Test
    @DisplayName("软删文档：TrashCreated（domain=docs/ownerId=属主/actor=操作者/purgeAfter=+30d）；重复软删不重发")
    void trashDocEmitsTrashCreated() {
        String docId = seedDoc("u1", "待删文档");
        svc.trashDoc(docId, "u2");
        ServerEvent.TrashCreated created = (ServerEvent.TrashCreated) events.stream()
                .filter(x -> x instanceof ServerEvent.TrashCreated).findFirst().orElseThrow();
        assertEquals("docs", created.domain());
        assertEquals(docId, created.itemId());
        assertEquals("u1", created.ownerId(), "路由目标=文档属主");
        assertEquals("u2", created.actorUserId(), "actor=实际删除操作者");
        Duration untilPurge = Duration.between(LocalDateTime.now(),
                LocalDateTime.ofInstant(created.purgeAfter(), ZoneId.systemDefault()));
        assertTrue(untilPurge.compareTo(Duration.ofDays(29)) >= 0 && untilPurge.compareTo(Duration.ofDays(30)) <= 0,
                "purgeAfter≈软删时刻+30d（断言时点晚于软删，区间 [29d,30d]）: " + untilPurge);
        int before = (int) events.stream().filter(x -> x instanceof ServerEvent.TrashCreated).count();
        svc.trashDoc(docId, "u2");
        assertEquals(before, events.stream().filter(x -> x instanceof ServerEvent.TrashCreated).count(),
                "幂等：重复软删不重发");
    }

    @Test
    @DisplayName("软删块文档：同口径 TrashCreated；无 actor 旧路径不发")
    void trashBlockEmitsAndLegacySilent() {
        String blockId = seedBlockDoc("u1", "块文档");
        svc.trashBlock(blockId);
        assertTrue(events.stream().noneMatch(x -> x instanceof ServerEvent.TrashCreated),
                "无 actor 旧路径不发（事件须可追溯操作者）");
        svc.trashBlock(blockId, "u1");
        // 幂等：首次软删已发生（上一步 legacy 调用已软删）→ 不再发
        assertEquals(0, events.stream().filter(x -> x instanceof ServerEvent.TrashCreated).count());
        // 新块文档验证发射
        String fresh = seedBlockDoc("u2", "新块文档");
        svc.trashBlock(fresh, "u2");
        ServerEvent.TrashCreated created = (ServerEvent.TrashCreated) events.stream()
                .filter(x -> x instanceof ServerEvent.TrashCreated).findFirst().orElseThrow();
        assertEquals(fresh, created.itemId());
        assertEquals("u2", created.ownerId());
    }

    @Test
    @DisplayName("单项彻底删（块文档）：PurgeCompleted(count=1, actor=本人)")
    void purgeSingleEmitsPurgeCompleted() {
        String blockId = seedBlockDoc("u1", "块文档");
        svc.trashBlock(blockId, "u1");
        events.clear();
        svc.purge("u1", blockId);
        ServerEvent.PurgeCompleted completed = (ServerEvent.PurgeCompleted) events.stream()
                .filter(x -> x instanceof ServerEvent.PurgeCompleted).findFirst().orElseThrow();
        assertEquals("docs", completed.domain());
        assertEquals(1, completed.purgedCount());
        assertEquals(List.of(blockId), completed.itemIds());
        assertEquals("u1", completed.actorUserId());
    }

    @Test
    @DisplayName("清空回收站：PurgeCompleted 按本人（仅本人项）")
    void purgeAllEmitsPurgeCompleted() {
        String mine1 = seedBlockDoc("u1", "我的块一");
        String mine2 = seedBlockDoc("u1", "我的块二");
        String theirs = seedBlockDoc("u2", "别人的块");
        svc.trashBlock(mine1, "u1");
        svc.trashBlock(mine2, "u1");
        svc.trashBlock(theirs, "u2");
        events.clear();
        var result = svc.purgeAll("u1");
        assertEquals(2, ((Number) result.get("purgedCount")).intValue());
        ServerEvent.PurgeCompleted completed = (ServerEvent.PurgeCompleted) events.stream()
                .filter(x -> x instanceof ServerEvent.PurgeCompleted).findFirst().orElseThrow();
        assertEquals(2, completed.purgedCount());
        assertEquals("u1", completed.actorUserId());
        assertTrue(completed.itemIds().containsAll(List.of(mine1, mine2)));
        assertFalse(completed.itemIds().contains(theirs), "他人项不在本人通知内");
    }

    @Test
    @DisplayName("到期清理：跨属主按属主分组发 PurgeCompleted（actor=属主）；到期批注不属用户资源不发")
    void purgeExpiredGroupsByOwner() throws Exception {
        String u1Block = seedBlockDoc("u1", "u1 到期块");
        String u2Block = seedBlockDoc("u2", "u2 到期块");
        svc.trashBlock(u1Block, "u1");
        svc.trashBlock(u2Block, "u2");
        LocalDateTime past = LocalDateTime.now().minusDays(31);
        setDeletedAt("docs_block_doc", u1Block, past);
        setDeletedAt("docs_block_doc", u2Block, past);
        events.clear();
        var result = svc.purgeExpired();
        assertEquals(2, ((Number) result.get("purgedCount")).intValue(), "块文档路径不依赖存储");
        List<ServerEvent.PurgeCompleted> completed = events.stream()
                .filter(x -> x instanceof ServerEvent.PurgeCompleted)
                .map(x -> (ServerEvent.PurgeCompleted) x).toList();
        assertEquals(2, completed.size(), "按属主分组（u1+u2）");
        ServerEvent.PurgeCompleted u1Batch = completed.stream()
                .filter(x -> x.actorUserId().equals("u1")).findFirst().orElseThrow();
        assertEquals(1, u1Batch.purgedCount());
        assertTrue(u1Batch.itemIds().contains(u1Block), "u1 批含其项");
        ServerEvent.PurgeCompleted u2Batch = completed.stream()
                .filter(x -> x.actorUserId().equals("u2")).findFirst().orElseThrow();
        assertTrue(u2Batch.itemIds().contains(u2Block), "u2 批含其项");
        assertFalse(u1Batch.itemIds().contains(u2Block), "跨属主不串批");
        assertEquals(0, events.stream().filter(x -> x instanceof ServerEvent.TrashCreated).count(),
                "清理不发软删事件");
    }

    // ---------- 夹具 ----------

    private String seedDoc(String userId, String title) {
        DocItem d = new DocItem();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setFormat("md");
        d.setObjectKey("docs/" + userId + "/" + UUID.randomUUID() + ".md");
        d.setFileSize(10L);
        d.setContentText("正文");
        d.setCreatedAt(LocalDateTime.now());
        data.mapper(DocMapper.class).insert(d);
        return d.getId();
    }

    private String seedBlockDoc(String userId, String title) {
        BlockDoc d = new BlockDoc();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setBlocksJson(SAMPLE_BLOCKS);
        d.setContentText("正文");
        d.setCreatedAt(LocalDateTime.now());
        d.setUpdatedAt(LocalDateTime.now());
        d.setVersion(1L);
        data.mapper(BlockDocMapper.class).insert(d);
        return d.getId();
    }

    private void setDeletedAt(String table, String id, LocalDateTime deletedAt) throws Exception {
        try (Connection conn = data.dataSource().getConnection();
             var st = conn.prepareStatement("UPDATE " + table + " SET deleted_at = ?, purge_after = ? WHERE id = ?")) {
            st.setObject(1, deletedAt);
            st.setObject(2, deletedAt.plusDays(30));
            st.setObject(3, id);
            st.executeUpdate();
        }
    }
}
