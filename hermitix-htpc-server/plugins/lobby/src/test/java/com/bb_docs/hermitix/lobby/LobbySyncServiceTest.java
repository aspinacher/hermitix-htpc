package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.service.LobbySyncService;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 同步域核心回归（H2 + 真实 DataAccess + 真实 mapper XML）。
 *
 * <p>覆盖 S1 修复：
 * <ul>
 *   <li><b>L-4 租户隔离</b>：A 用户 push 的数据，B 用户 pull 不到；journal 一律带 user_id。</li>
 *   <li><b>L-10 未知实体显式 reject</b>：push 未知 entity 计入 rejects，不静默丢弃。</li>
 *   <li>LWW：低版本 push 不覆盖高版本；force=true 强制覆盖。</li>
 * </ul>
 */
class LobbySyncServiceTest {

    private DataAccess data;
    private LobbySyncService sync;

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_test");
        sync = new LobbySyncService(data);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private static Map<String, Object> change(String entity, String id, long version, Map<String, Object> payload) {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("entity", entity);
        map.put("entity_id", id);
        map.put("op", "upsert");
        map.put("version", version);
        map.put("payload", payload);
        return map;
    }

    @Test
    void pushWritesJournalWithUserId() {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("title", "测试游戏");
        payload.put("normalized_title", "测试游戏");
        LobbySyncService.PushResult result = sync.push(7L, List.of(change("game", "g1", 1L, payload)), false);
        assertEquals(1, result.applied());
        assertEquals(0, result.rejected());

        var journal = data.mapper(com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper.class)
                .selectSnapshotGames(7L, 10);
        assertFalse(journal.isEmpty(), "journal 应记录变更");
        assertEquals(7L, journal.get(0).userId(), "journal 必须带 user_id（L-4）");
        assertEquals("game", journal.get(0).entity());
        assertEquals("g1", journal.get(0).entityId());
    }

    @Test
    void tenantIsolationOtherUserCannotSeeJournal() {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("title", "A 的游戏");
        payload.put("normalized_title", "a");
        sync.push(1L, List.of(change("game", "ga", 1L, payload)), false);

        // B 用户拉不到 A 的 journal
        var journalB = data.mapper(com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper.class)
                .selectSnapshotGames(2L, 10);
        assertTrue(journalB.isEmpty(), "B 用户不得看到 A 的 journal（L-4 租户隔离）");

        LobbySyncService.PullResult pullB = sync.pull(2L, 0L, 50);
        @SuppressWarnings("unchecked")
        List<Object> changes = (List<Object>) pullB.entities().get("changes");
        assertNotNull(changes);
        assertTrue(changes.isEmpty(), "B 用户增量拉取应为空");
    }

    @Test
    void unknownEntityIsRejectedExplicitly() {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("title", "x");
        LobbySyncService.PushResult result = sync.push(1L, List.of(change("unknown_entity", "x1", 1L, payload)), false);
        assertEquals(0, result.applied(), "未知实体不得应用");
        assertEquals(1, result.rejected(), "未知实体必须显式 reject（L-10）");
        assertTrue(result.rejects().get(0).contains("unknown entity"));
    }

    @Test
    void lwwIgnoresOlderVersionButForceOverrides() {
        Map<String, Object> v2 = new LinkedHashMap<>();
        v2.put("title", "版本2");
        v2.put("normalized_title", "v2");
        sync.push(1L, List.of(change("game", "g", 2L, v2)), false);

        Map<String, Object> v1 = new LinkedHashMap<>();
        v1.put("title", "版本1");
        v1.put("normalized_title", "v1");
        sync.push(1L, List.of(change("game", "g", 1L, v1)), false);

        var mapper = data.mapper(com.bb_docs.hermitix.lobby.mapper.GameMapper.class);
        var row = mapper.selectByIdAndUser("g", 1L);
        assertNotNull(row);
        assertEquals("版本2", row.title(), "低版本 push 不应覆盖（LWW）");

        sync.push(1L, List.of(change("game", "g", 1L, v1)), true);
        row = mapper.selectByIdAndUser("g", 1L);
        assertEquals("版本1", row.title(), "force=true 应强制覆盖");
    }

    @Test
    void deleteCreatesTombstone() {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("title", "待删");
        payload.put("normalized_title", "待删");
        sync.push(3L, List.of(change("game", "gd", 1L, payload)), false);

        Map<String, Object> del = new LinkedHashMap<>();
        del.put("deleted", true);
        List<Map<String, Object>> changes = new ArrayList<>();
        Map<String, Object> change = new LinkedHashMap<>();
        change.put("entity", "game");
        change.put("entity_id", "gd");
        change.put("op", "delete");
        change.put("version", 2L);
        change.put("payload", del);
        changes.add(change);
        sync.push(3L, changes, false);

        var row = data.mapper(com.bb_docs.hermitix.lobby.mapper.GameMapper.class).selectByIdAndUser("gd", 3L);
        assertNotNull(row);
        assertTrue(row.deleted(), "删除应写墓碑（软删）");
    }
}
