package com.bb_docs.hermitix.server.sync;

import static org.junit.jupiter.api.Assertions.*;

import java.util.Map;
import org.apache.ibatis.session.SqlSession;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;

import com.bb_docs.hermitix.server.db.Db;
import com.bb_docs.hermitix.server.db.Games;
import com.bb_docs.hermitix.server.db.Pull;
import com.bb_docs.hermitix.server.db.Q;

/// C1b/C1c/C1e 落库用例：H2（MySQL 模式）内存库直连 Db 层，无需 Docker/外部 MySQL。
/// 覆盖：games 资料列扩（C1c）、game_tags 单调版本 + 墓碑复活（C1b）、
/// emulator_profiles LWW + 软删（C1b）、Pull 快照带出（P5/P7）、未知实体拒绝。
class SyncApplyH2Test {

    @BeforeAll
    static void initDb() {
        Db.init("jdbc:h2:mem:c1test;MODE=MySQL;DATABASE_TO_LOWER=TRUE;CASE_INSENSITIVE_IDENTIFIERS=TRUE", "sa", "", false);
        Db.inTx(s -> {
            exec(s, "CREATE TABLE games (id VARCHAR(36) PRIMARY KEY, user_id VARCHAR(36), title VARCHAR(255), normalized_title VARCHAR(255), summary VARCHAR(4096), release_date DATE, cover_url VARCHAR(512), rating DOUBLE, version BIGINT NOT NULL DEFAULT 1, deleted INT NOT NULL DEFAULT 0, updated_at TIMESTAMP)");
            exec(s, "CREATE TABLE favorites (id VARCHAR(36) PRIMARY KEY, user_id VARCHAR(36), game_id VARCHAR(36), version BIGINT NOT NULL DEFAULT 1, deleted INT NOT NULL DEFAULT 0, updated_at TIMESTAMP)");
            exec(s, "CREATE TABLE tags (id VARCHAR(36) PRIMARY KEY, user_id VARCHAR(36), name VARCHAR(64), color VARCHAR(16), version BIGINT NOT NULL DEFAULT 1, deleted INT NOT NULL DEFAULT 0, updated_at TIMESTAMP)");
            exec(s, "CREATE TABLE game_tags (game_id VARCHAR(36) NOT NULL, tag_id VARCHAR(36) NOT NULL, version BIGINT NOT NULL DEFAULT 1, deleted INT NOT NULL DEFAULT 0, updated_at TIMESTAMP, PRIMARY KEY (game_id, tag_id))");
            exec(s, "CREATE TABLE emulator_profiles (id VARCHAR(36) PRIMARY KEY, user_id VARCHAR(36) NOT NULL, name VARCHAR(128), system_name VARCHAR(64), os VARCHAR(32), arch VARCHAR(16), executable_path VARCHAR(512), args_template VARCHAR(4096), rom_extensions VARCHAR(255), launch_mode VARCHAR(32), version BIGINT NOT NULL DEFAULT 1, deleted INT NOT NULL DEFAULT 0, updated_at TIMESTAMP)");
            return null;
        });
    }

    private static void exec(SqlSession s, String sql) {
        Q.exec(s, sql);
    }

    private static void seed(String sql, Object... args) {
        Db.inTx(s -> {
            Q.exec(s, sql, args);
            return null;
        });
    }

    private static Long scalar(String sql, Object... args) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, sql, args);
            return row == null ? null : ((Number) row.values().iterator().next()).longValue();
        });
    }

    private final SyncService svc = new SyncService((event, payload) -> {});

    @Test
    void gamesProfileColumnsRoundTrip() {
        String payload = """
                {"id":"g-h2-1","title":"Contra","normalizedTitle":"contra","summary":"run-and-gun","releaseDate":"2020-01-02","coverUrl":"http://c/1.png","rating":8.5}""";
        assertEquals(3L, svc.applyOne("u-games", "games", "g-h2-1", "upsert", 3L, false, payload));
        Games.Row row = Games.find("g-h2-1", "u-games");
        assertEquals("Contra", row.title());
        assertEquals("run-and-gun", row.summary());
        assertEquals("2020-01-02", row.releaseDate());
        assertEquals("http://c/1.png", row.coverUrl());
        assertEquals(8.5, row.rating(), 1e-6);
        // 缺省字段 → NULL
        String p2 = """
                {"id":"g-h2-2","title":"Solo","normalizedTitle":"solo"}""";
        assertEquals(1L, svc.applyOne("u-games", "games", "g-h2-2", "upsert", 1L, false, p2));
        Games.Row row2 = Games.find("g-h2-2", "u-games");
        assertNull(row2.summary());
        assertNull(row2.releaseDate());
        assertNull(row2.rating());
        // LWW：旧版本被拒
        assertEquals(0L, svc.applyOne("u-games", "games", "g-h2-1", "upsert", 2L, false,
                """
                {"id":"g-h2-1","title":"Old","normalizedTitle":"old"}"""));
        assertEquals("Contra", Games.find("g-h2-1", "u-games").title());
    }

    @Test
    void gameTagsMonotonicVersionAndTombstone() {
        seed("INSERT INTO games(id, user_id, title, normalized_title, version, deleted, updated_at) VALUES('g-tag-1', 'u-tags', 'T', 't', 1, 0, CURRENT_TIMESTAMP)");
        seed("INSERT INTO tags(id, user_id, name, version, deleted, updated_at) VALUES('t-tag-1', 'u-tags', 'act', 1, 0, CURRENT_TIMESTAMP)");
        String up = """
                {"gameId":"g-tag-1","tagId":"t-tag-1"}""";
        assertEquals(1L, svc.applyOne("u-tags", "game_tags", "any-id", "upsert", 1L, false, up));
        // 服务端单调版本：重放（同客户端版本）也 +1，删后重关联必胜
        assertEquals(2L, svc.applyOne("u-tags", "game_tags", "any-id-2", "upsert", 1L, false, up));
        assertEquals(1L, scalar("SELECT COUNT(*) AS c FROM game_tags WHERE game_id='g-tag-1' AND tag_id='t-tag-1' AND deleted=0"));
        assertEquals(3L, svc.applyOne("u-tags", "game_tags", "any-id-3", "delete", 1L, false, up));
        assertEquals(1L, scalar("SELECT deleted AS c FROM game_tags WHERE game_id='g-tag-1' AND tag_id='t-tag-1'"));
        // 删后重关联：复活
        assertEquals(4L, svc.applyOne("u-tags", "game_tags", "any-id-4", "upsert", 1L, false, up));
        assertEquals(0L, scalar("SELECT deleted AS c FROM game_tags WHERE game_id='g-tag-1' AND tag_id='t-tag-1'"));
        // 归属校验：非本人 tag → 拒绝
        seed("INSERT INTO tags(id, user_id, name, version, deleted, updated_at) VALUES('t-other', 'u-someone-else', 'x', 1, 0, CURRENT_TIMESTAMP)");
        assertEquals(0L, svc.applyOne("u-tags", "game_tags", "any-id-5", "upsert", 1L, false,
                """
                {"gameId":"g-tag-1","tagId":"t-other"}"""));
        // payload 缺键 → 0（丢弃，不写 journal）
        assertEquals(0L, svc.applyOne("u-tags", "game_tags", "any-id-6", "upsert", 1L, false, "{}"));
    }

    @Test
    void emulatorProfilesLwwAndSoftDelete() {
        String up = """
                {"name":"RetroArch","systemName":"多系统","os":"windows","arch":"x64","executablePath":"C:/ra.exe","argsTemplate":"-L {core} {rom}","romExtensions":"nes;sfc","launchMode":"retroarch"}""";
        assertEquals(1L, svc.applyOne("u-emu", "emulator_profiles", "p-emu-1", "upsert", 1L, false, up));
        // 旧版本拒绝（LWW）
        assertEquals(0L, svc.applyOne("u-emu", "emulator_profiles", "p-emu-1", "upsert", 1L, false,
                """
                {"name":"Old","os":"windows","arch":"x64"}"""));
        assertEquals(1L, scalar("SELECT COUNT(*) AS c FROM emulator_profiles WHERE id='p-emu-1' AND name='RetroArch'"));
        // 软删（墓碑落库）
        svc.applyOne("u-emu", "emulator_profiles", "p-emu-1", "delete", 2L, false, "{}");
        assertEquals(1L, scalar("SELECT deleted AS c FROM emulator_profiles WHERE id='p-emu-1'"));
        // 新版本复活
        assertEquals(3L, svc.applyOne("u-emu", "emulator_profiles", "p-emu-1", "upsert", 3L, false, up));
        assertEquals(0L, scalar("SELECT deleted AS c FROM emulator_profiles WHERE id='p-emu-1'"));
    }

    @Test
    void snapshotBringsCatalogEntities() {
        seed("INSERT INTO games(id, user_id, title, normalized_title, summary, release_date, cover_url, rating, version, deleted, updated_at) VALUES('g-snap-1', 'u-snap', 'Snap Game', 'snap game', 'sum', '2021-03-04', 'http://c/s.png', 7.5, 2, 0, CURRENT_TIMESTAMP)");
        seed("INSERT INTO favorites(id, user_id, game_id, version, deleted, updated_at) VALUES('f-snap-1', 'u-snap', 'g-snap-1', 1, 0, CURRENT_TIMESTAMP)");
        seed("INSERT INTO tags(id, user_id, name, version, deleted, updated_at) VALUES('t-snap-1', 'u-snap', 'rpg', 1, 0, CURRENT_TIMESTAMP)");
        seed("INSERT INTO game_tags(game_id, tag_id, version, deleted, updated_at) VALUES('g-snap-1', 't-snap-1', 1, 0, CURRENT_TIMESTAMP)");
        seed("INSERT INTO emulator_profiles(id, user_id, name, system_name, os, arch, executable_path, args_template, rom_extensions, launch_mode, version, deleted, updated_at) VALUES('p-snap-1', 'u-snap', 'Mesen', 'NES', 'windows', 'x64', 'C:/m.exe', '{rom}', 'nes', 'standalone', 1, 0, CURRENT_TIMESTAMP)");

        var entries = Pull.snapshot("u-snap", 100);
        var gameEntries = entries.stream().filter(e -> e.entity().equals("games")).toList();
        assertEquals(1, gameEntries.size());
        assertEquals(2L, gameEntries.get(0).version());
        assertTrue(gameEntries.get(0).payload().contains("\"title\":\"Snap Game\""));
        assertTrue(gameEntries.get(0).payload().contains("\"releaseDate\":\"2021-03-04\""));

        var gtags = entries.stream().filter(e -> e.entity().equals("game_tags")).toList();
        assertEquals(1, gtags.size());
        assertEquals("g-snap-1:t-snap-1", gtags.get(0).id());
        assertTrue(gtags.get(0).payload().contains("\"gameId\":\"g-snap-1\""));

        var emu = entries.stream().filter(e -> e.entity().equals("emulator_profiles")).toList();
        assertEquals(1, emu.size());
        assertTrue(emu.get(0).payload().contains("\"systemName\":\"NES\""));
        assertEquals(1L, emu.get(0).version());
    }

    @Test
    void unknownEntityRejectedWithoutDbWrite() {
        assertEquals(-1L, svc.applyOne("u-x", "no_such_entity", "id-x", "upsert", 1L, false, "{}"));
    }
}
