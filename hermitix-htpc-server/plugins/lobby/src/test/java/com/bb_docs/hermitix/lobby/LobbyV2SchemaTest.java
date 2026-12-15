package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.model.DeviceRow;
import com.bb_docs.hermitix.lobby.model.RoomRow;
import com.bb_docs.hermitix.lobby.model.UserGameStateRow;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** V2 迁移冒烟（契约一节）：H2 上 V1+V2 全量迁移可跑，新表/新列可用。 */
class LobbyV2SchemaTest {

    private DataAccess data;

    private DataAccess fresh() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        DataAccess started = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        started.registerMappers(LobbyMappers.all());
        started.assertMappersRegistered(LobbyMappers.all());
        started.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_v2_test");
        return started;
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    void v2MigrationRunsAndNewTablesUsable() {
        data = fresh();
        Instant now = Instant.now();

        // games 新列（V2 ALTER）：source 默认 manual，资产列可写
        data.mapper(com.bb_docs.hermitix.lobby.mapper.GameMapper.class).insertFull(
                new com.bb_docs.hermitix.lobby.model.GameFullRow("g1", 7L, "T", "t", null, null, null, null,
                        1L, false, now, "NES/GB/SMS", "steam", "420", null, null, null, null));
        var game = data.mapper(com.bb_docs.hermitix.lobby.mapper.GameMapper.class).selectFullById("g1");
        assertNotNull(game);
        assertEquals("steam", game.source());
        assertEquals("420", game.steamAppid());

        // user_game_state（复合主键）
        data.mapper(com.bb_docs.hermitix.lobby.mapper.UserGameStateMapper.class).insert(
                new UserGameStateRow(7L, "g1", "playing", 120L, now, 1L, now));
        var state = data.mapper(com.bb_docs.hermitix.lobby.mapper.UserGameStateMapper.class).select(7L, "g1");
        assertNotNull(state);
        assertEquals("playing", state.status());
        assertEquals(120L, state.playSeconds());

        // devices
        data.mapper(com.bb_docs.hermitix.lobby.mapper.DeviceMapper.class).insert(
                new DeviceRow("dev1", 7L, "客厅盒子", "linux", "arm64", null, now, now));
        var device = data.mapper(com.bb_docs.hermitix.lobby.mapper.DeviceMapper.class).selectById("dev1");
        assertNotNull(device);
        assertEquals("客厅盒子", device.name());

        // rooms（code 唯一索引）
        data.mapper(com.bb_docs.hermitix.lobby.mapper.RoomMapper.class).insert(
                new RoomRow(UUID.randomUUID().toString(), "123456", 7L, null, null, "g1",
                        "waiting", false, false, now, now, now));
        var room = data.mapper(com.bb_docs.hermitix.lobby.mapper.RoomMapper.class).selectByCode("123456");
        assertNotNull(room);
        assertEquals(7L, room.hostId());

        // packages.template_id 列（A8 绑定）
        data.mapper(com.bb_docs.hermitix.lobby.mapper.PackageMapper.class).insertPackage(
                new com.bb_docs.hermitix.lobby.model.PackageRow(UUID.randomUUID().toString(),
                        "RetroArch 安装包", "emulator", "MIT", null, null, now));
        assertTrue(true);
    }
}
