package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.model.GameRow;
import com.bb_docs.hermitix.lobby.service.LobbyCatalogService;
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

    @Test
    void fullSnapshotIncludesGlobalAndOwnGamesOnly() {
        new LobbyCatalogService(data).createGame(Map.of(
                "id", "global", "title", "共享目录", "normalized_title", "shared"));
        sync.push(1L, List.of(change("game", "own", 1L,
                Map.of("title", "自己的游戏", "normalized_title", "own"))), false);
        sync.push(2L, List.of(change("game", "other", 1L,
                Map.of("title", "他人的游戏", "normalized_title", "other"))), false);

        List<String> ids = sync.pull(1L, 0L, 50).entities().get("games").stream()
                .map(row -> ((GameRow) row).id()).toList();
        assertTrue(ids.contains("global"), "全量快照应含管理员全局目录");
        assertTrue(ids.contains("own"), "全量快照不得漏掉请求者自己的游戏");
        assertFalse(ids.contains("other"), "全量快照不得混入其他租户的游戏");
    }

    @Test
    void fullCursorCoversAllEntitiesAndIncrementalHonorsCursor() {
        sync.push(1L, List.of(change("tag", "t1", 1L, Map.of("name", "标签"))), false);
        long cursor = sync.pull(1L, 0L, 50).cursor();
        assertTrue(cursor > 0L, "只有 tag 变更时全量游标也必须推进");

        var initialDelta = sync.pull(1L, cursor, 50);
        assertTrue(initialDelta.entities().get("changes").isEmpty(), "游标后的空增量不得重放旧 journal");

        sync.push(1L, List.of(change("favorite", "f1", 1L, Map.of("game_id", "g1"))), false);
        var delta = sync.pull(1L, cursor, 50);
        assertEquals(1, delta.entities().get("changes").size(), "增量应覆盖 game 以外的实体");
        assertTrue(delta.cursor() > cursor, "增量游标必须单调推进");
    }

    @Test
    void gameTagDeleteAndReviveUseServerMonotonicVersion() {
        sync.push(1L, List.of(
                change("game", "g1", 1L, Map.of("title", "游戏", "normalized_title", "game")),
                change("tag", "t1", 1L, Map.of("name", "标签"))), false);
        Map<String, Object> payload = Map.of("game_id", "g1", "tag_id", "t1");
        sync.push(1L, List.of(change("game_tag", "g1:t1", 1L, payload)), false);

        Map<String, Object> delete = change("game_tag", "g1:t1", 1L, payload);
        delete.put("op", "delete");
        sync.push(1L, List.of(delete), false);
        var mapper = data.mapper(com.bb_docs.hermitix.lobby.mapper.GameTagMapper.class);
        var row = mapper.select("g1", "t1");
        assertNotNull(row);
        assertTrue(row.deleted(), "相同客户端版本的删除仍须按服务端单调策略应用");
        assertEquals(2L, row.version());

        sync.push(1L, List.of(change("game_tag", "g1:t1", 1L, payload)), false);
        row = mapper.select("g1", "t1");
        assertFalse(row.deleted(), "删除后的重关联必须复活墓碑");
        assertEquals(3L, row.version());
        var journal = data.mapper(com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper.class)
                .selectSnapshotGameTags(1L, 1);
        assertEquals(3L, journal.get(0).version(), "journal 版本必须与实际落库版本一致");
    }

    @Test
    void gameTagRejectsCrossTenantGameOrTag() {
        sync.push(1L, List.of(
                change("game", "g1", 1L, Map.of("title", "A 游戏", "normalized_title", "g1")),
                change("tag", "t1", 1L, Map.of("name", "A 标签"))), false);
        sync.push(2L, List.of(change("game", "g2", 1L,
                Map.of("title", "B 游戏", "normalized_title", "g2"))), false);

        var foreignTag = sync.push(2L, List.of(change("game_tag", "g2:t1", 1L,
                Map.of("game_id", "g2", "tag_id", "t1"))), false);
        assertEquals(1, foreignTag.rejected(), "不得使用其他租户的标签写关联");
        var foreignGame = sync.push(1L, List.of(change("game_tag", "g2:t1", 1L,
                Map.of("game_id", "g2", "tag_id", "t1"))), false);
        assertEquals(1, foreignGame.rejected(), "不得修改其他租户私有游戏的关联");
        assertEquals(0, data.mapper(com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper.class)
                .selectSnapshotGameTags(2L, 10).size(), "被拒绝的关联不得写 journal");
    }

    @Test
    void catalogUpdateChangesExistingGlobalRow() {
        LobbyCatalogService catalog = new LobbyCatalogService(data);
        catalog.createGame(Map.of("id", "global", "title", "旧标题", "normalized_title", "old"));

        Map<String, Object> result = catalog.updateGame("global", Map.of("title", "新标题"));
        assertEquals("updated", result.get("status"));
        GameRow row = data.mapper(com.bb_docs.hermitix.lobby.mapper.GameMapper.class)
                .selectGlobalById("global");
        assertEquals("新标题", row.title());
        assertEquals(2L, row.version(), "目录更新应递增既有行版本，而不是重复 INSERT 主键");
    }
}
