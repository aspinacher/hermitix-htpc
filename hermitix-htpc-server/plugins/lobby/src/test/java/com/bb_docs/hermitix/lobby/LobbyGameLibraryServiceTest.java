package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.FavoriteMapper;
import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.GameTagMapper;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper;
import com.bb_docs.hermitix.lobby.mapper.TagMapper;
import com.bb_docs.hermitix.lobby.model.GameFullRow;
import com.bb_docs.hermitix.lobby.model.GameTagRow;
import com.bb_docs.hermitix.lobby.model.JournalRow;
import com.bb_docs.hermitix.lobby.service.LobbyGameLibraryService;
import com.bb_docs.hermitix.lobby.service.SteamAppDetailsProvider;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 游戏库服务回归（契约二/三节；H2 + 真实 mapper XML）。
 * 覆盖：合并目录、收藏幂等、标签 CRUD 与级联、游玩状态、Steam 导入去重（桩）、journal 同源。
 */
class LobbyGameLibraryServiceTest {

    private DataAccess data;
    private LobbyGameLibraryService library;
    private StubSteam steam;

    /** Steam 桩：appid → 详情；未登记 appid 抛错（模拟拉取失败）。 */
    static final class StubSteam implements SteamAppDetailsProvider {
        final Map<String, Map<String, Object>> details = new HashMap<>();

        @Override
        public Map<String, Object> appDetails(String appId) {
            Map<String, Object> found = details.get(appId);
            if (found == null) {
                throw new IllegalStateException("Steam 未找到 appid=" + appId);
            }
            return found;
        }
    }

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_lib_test");
        steam = new StubSteam();
        library = new LobbyGameLibraryService(data, steam);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private String insertGlobal(String id, String title) {
        data.mapper(GameMapper.class).insertFull(new GameFullRow(id, null, title, title.toLowerCase(java.util.Locale.ROOT),
                null, null, null, null, 1L, false, Instant.now(), null, "manual", null, null, null, null, null));
        return id;
    }

    @Test
    void mergedCatalogIncludesGlobalAndOwnWithEnrichment() {
        insertGlobal("g-global", "共享游戏");
        Map<String, Object> created = library.create(7L, Map.of("title", "我的游戏", "systemName", "NES"));
        String ownId = String.valueOf(created.get("id"));
        library.favorite(7L, ownId);
        String tagId = String.valueOf(library.createTag(7L, "常玩", "#ff0000").get("id"));
        library.bindTag(7L, ownId, tagId);
        library.setStatus(7L, ownId, "playing");

        Map<String, Object> page = library.library(7L, null, null, null, null, null, 100, 0);
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> items = (List<Map<String, Object>>) page.get("items");
        assertEquals(2, items.size(), "合并目录=全局+本人");

        Map<String, Object> ownItem = items.stream().filter(i -> ownId.equals(i.get("id"))).findFirst().orElseThrow();
        assertEquals(true, ownItem.get("favorite"));
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> tags = (List<Map<String, Object>>) ownItem.get("tags");
        assertEquals(1, tags.size());
        assertEquals("常玩", tags.get(0).get("name"));
        @SuppressWarnings("unchecked")
        Map<String, Object> state = (Map<String, Object>) ownItem.get("state");
        assertEquals("playing", state.get("status"));
        assertEquals(0L, state.get("playSeconds"));

        Map<String, Object> globalItem = items.stream().filter(i -> "g-global".equals(i.get("id"))).findFirst().orElseThrow();
        assertEquals(false, globalItem.get("favorite"), "全局游戏默认未收藏");
        assertEquals("unplayed", ((Map<String, Object>) globalItem.get("state")).get("status"), "无状态行默认 unplayed");

        // 过滤：favorite=true 只剩本人；status=playing 只剩本人
        assertEquals(1, ((List<?>) library.library(7L, null, null, null, true, null, 100, 0).get("items")).size());
        assertEquals(1, ((List<?>) library.library(7L, null, "playing", null, null, null, 100, 0).get("items")).size());
        // 其他用户看不到本人私有，只看到全局
        assertEquals(1, ((List<?>) library.library(8L, null, null, null, null, null, 100, 0).get("items")).size());
        // q 模糊
        assertEquals(1, ((List<?>) library.library(7L, null, null, null, null, "共享", 100, 0).get("items")).size());
        // 分页
        Map<String, Object> paged = library.library(7L, null, null, null, null, null, 1, 1);
        assertEquals(2, paged.get("total"));
        assertEquals(1, ((List<?>) paged.get("items")).size());
    }

    @Test
    void createUpdateDeleteWriteJournalAndSoftDeleteCascades() {
        String id = String.valueOf(library.create(7L, Map.of("title", "游戏A", "summary", "简介")).get("id"));
        List<JournalRow> journal = data.mapper(SyncJournalMapper.class).selectSnapshotGames(7L, 10);
        assertEquals(1, journal.size(), "建游戏必须补 journal（C8 同源）");
        assertEquals("game", journal.get(0).entity());
        assertEquals(id, journal.get(0).entityId());
        assertTrue(journal.get(0).payload().contains("游戏A"));

        library.update(7L, false, id, Map.of("title", "游戏A2"));
        GameFullRow row = data.mapper(GameMapper.class).selectFullById(id);
        assertEquals("游戏A2", row.title());
        assertEquals(2L, row.version());

        // 标签绑定后软删游戏 → game_tags 联动软删 + journal
        String tagId = String.valueOf(library.createTag(7L, "标签1", null).get("id"));
        library.bindTag(7L, id, tagId);
        library.delete(7L, false, id);
        assertTrue(data.mapper(GameMapper.class).selectFullById(id).deleted(), "删除应为软删");
        GameTagRow link = data.mapper(GameTagMapper.class).select(id, tagId);
        assertNotNull(link);
        assertTrue(link.deleted(), "game_tags 应联动软删");
        List<JournalRow> tagJournals = data.mapper(SyncJournalMapper.class).selectSnapshotGameTags(7L, 10);
        assertTrue(tagJournals.stream().anyMatch(j -> "delete".equals(j.op()) && j.entityId().equals(id + ":" + tagId)),
                "级联解绑必须补 game_tag delete journal");

        // 他人不可见、不可改
        assertThrows(ApiException.class, () -> library.detail(8L, id));
        ApiException foreign = assertThrows(ApiException.class,
                () -> library.update(8L, false, id, Map.of("title", "x")));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code());
    }

    @Test
    void globalGameRequiresAdminForWrite() {
        insertGlobal("g1", "全局游戏");
        ApiException update = assertThrows(ApiException.class,
                () -> library.update(7L, false, "g1", Map.of("title", "x")));
        assertEquals(ErrorCode.FORBIDDEN, update.code(), "全局条目普通用户不可改");
        library.update(7L, true, "g1", Map.of("title", "管理员改名"));
        assertEquals("管理员改名", data.mapper(GameMapper.class).selectFullById("g1").title());
        assertThrows(ApiException.class, () -> library.delete(7L, false, "g1"));
        library.delete(7L, true, "g1");
        assertTrue(data.mapper(GameMapper.class).selectFullById("g1").deleted());
    }

    @Test
    void statusAndPlayStateTransitions() {
        String id = String.valueOf(library.create(7L, Map.of("title", "游戏B")).get("id"));
        Map<String, Object> state = library.setStatus(7L, id, "cleared");
        assertEquals("cleared", state.get("status"));
        assertEquals(0L, state.get("playSeconds"));

        // unplayed → play 转 playing 并累计
        library.setStatus(7L, id, "unplayed");
        Map<String, Object> played = library.recordPlay(7L, id, 300L);
        assertEquals("playing", played.get("status"), "unplayed 游玩后应转 playing");
        assertEquals(300L, played.get("playSeconds"));
        assertNotNull(played.get("lastPlayedAt"));
        played = library.recordPlay(7L, id, 120L);
        assertEquals(420L, played.get("playSeconds"), "play_seconds 应累加");
        assertEquals("playing", played.get("status"));

        assertThrows(ApiException.class, () -> library.recordPlay(7L, id, 0L), "seconds<=0 应拒绝");
        assertThrows(ApiException.class, () -> library.setStatus(7L, id, "bad-status"));

        // 状态不写 journal（契约 C8：user_game_state 不写）
        assertTrue(data.mapper(SyncJournalMapper.class).selectSnapshotGames(7L, 50).stream()
                .allMatch(j -> !"user_game_state".equals(j.entity())));
    }

    @Test
    void favoriteIsIdempotentAndRevivesTombstone() {
        String id = String.valueOf(library.create(7L, Map.of("title", "游戏C")).get("id"));
        library.favorite(7L, id);
        library.favorite(7L, id);
        assertEquals(1, data.mapper(FavoriteMapper.class).selectAllByUser(7L).stream()
                .filter(f -> id.equals(f.gameId()) && !f.deleted()).count(), "重复收藏不得产生多行");

        library.unfavorite(7L, id);
        assertTrue(data.mapper(FavoriteMapper.class).selectByGameAndUser(id, 7L).deleted());
        library.unfavorite(7L, id);
        assertTrue(data.mapper(FavoriteMapper.class).selectByGameAndUser(id, 7L).deleted(), "重复取消仍幂等");

        library.favorite(7L, id);
        assertFalse(data.mapper(FavoriteMapper.class).selectByGameAndUser(id, 7L).deleted(), "重新收藏应复活墓碑");

        // journal：favorite upsert/delete 各至少一条
        List<JournalRow> all = data.mapper(SyncJournalMapper.class).selectSnapshotFavorites(7L, 20);
        assertTrue(all.stream().anyMatch(j -> "upsert".equals(j.op())));
        assertTrue(all.stream().anyMatch(j -> "delete".equals(j.op())));
    }

    @Test
    void tagCrudAndBindValidation() {
        String tagId = String.valueOf(library.createTag(7L, "常玩", null).get("id"));
        assertEquals(1, library.listTags(7L).size());

        library.updateTag(7L, tagId, "常玩2", "#00ff00");
        assertEquals("常玩2", data.mapper(TagMapper.class).selectByIdAndUser(tagId, 7L).name());

        // 绑定校验：他人的 tag 拒绝
        String otherTag = String.valueOf(library.createTag(8L, "别人的", null).get("id"));
        String gameId = String.valueOf(library.create(7L, Map.of("title", "游戏D")).get("id"));
        ApiException foreign = assertThrows(ApiException.class, () -> library.bindTag(7L, gameId, otherTag));
        assertEquals(ErrorCode.FORBIDDEN, foreign.code(), "不得使用他人的标签");

        library.bindTag(7L, gameId, tagId);
        library.unbindTag(7L, gameId, tagId);
        assertTrue(data.mapper(GameTagMapper.class).select(gameId, tagId).deleted());
        library.unbindTag(7L, gameId, tagId);
        assertTrue(data.mapper(GameTagMapper.class).select(gameId, tagId).deleted(), "重复解绑幂等");

        // 删标签级联软删关联
        library.bindTag(7L, gameId, tagId);
        library.deleteTag(7L, tagId);
        assertTrue(data.mapper(GameTagMapper.class).select(gameId, tagId).deleted(), "删标签应级联解绑");
        assertTrue(data.mapper(TagMapper.class).selectByIdAndUser(tagId, 7L).deleted());
    }

    @Test
    void steamImportDedupByAppidAndBatch() {
        steam.details.put("420", Map.of(
                "appId", "420", "name", "Valve 游戏", "shortDescription", "简介",
                "headerImage", "http://img/420.jpg", "releaseDate", "Feb 12, 2004"));

        Map<String, Object> first = library.importSteam(7L, "420");
        assertEquals(true, first.get("imported"));
        @SuppressWarnings("unchecked")
        Map<String, Object> game = (Map<String, Object>) first.get("game");
        assertEquals("Valve 游戏", game.get("title"));
        assertEquals("steam", game.get("source"));
        assertEquals("420", game.get("steamAppid"));
        assertEquals("2004-02-12", game.get("releaseDate"), "Steam 日期应规范化为 ISO");

        // URL 解析 + 去重：同 appid 再导入 → imported=false 且返回同一条
        Map<String, Object> again = library.importSteam(7L, "https://store.steampowered.com/app/420/");
        assertEquals(false, again.get("imported"));
        @SuppressWarnings("unchecked")
        Map<String, Object> same = (Map<String, Object>) again.get("game");
        assertEquals(game.get("id"), same.get("id"));

        // 全局已存在同 appid → 也去重
        data.mapper(GameMapper.class).insertFull(new GameFullRow("g-steam", null, "全局版", "全局版",
                null, null, null, null, 1L, false, Instant.now(), null, "steam", "999", null, null, null, null));
        assertEquals(false, library.importSteam(7L, "999").get("imported"));

        // 批量：混合去重/成功/失败
        steam.details.put("777", Map.of("appId", "777", "name", "新游戏"));
        Map<String, Object> batch = library.importSteamBatch(7L, List.of("420", "https://store.steampowered.com/app/777/", "bad!"));
        assertEquals(1, batch.get("imported"), "新 appid 计 imported");
        assertEquals(1, batch.get("failed"), "坏输入计 failed；已存在/成功不计");
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> results = (List<Map<String, Object>>) batch.get("results");
        assertEquals(3, results.size());
        assertEquals(true, results.get(0).get("ok"));
        assertEquals(false, results.get(0).get("imported"), "重复导入 ok 但 imported=false");
        assertEquals(true, results.get(1).get("ok"), "777 是新 appid，应导入成功");
        assertNotNull(results.get(1).get("gameId"));

        // journal：steam 导入建游戏也写 game journal
        assertTrue(data.mapper(SyncJournalMapper.class).selectSnapshotGames(7L, 20).stream()
                .anyMatch(j -> "upsert".equals(j.op()) && j.payload().contains("steam")));
    }

    @Test
    void steamImportFailureMapsToExternal() {
        ApiException failure = assertThrows(ApiException.class, () -> library.importSteam(7L, "12345"));
        assertEquals(ErrorCode.EXTERNAL, failure.code());
    }
}
