package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.mapper.RoomMapper;
import com.bb_docs.hermitix.lobby.model.GameFullRow;
import com.bb_docs.hermitix.lobby.model.RoomRow;
import com.bb_docs.hermitix.lobby.service.LobbyRoomService;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 房间生命周期回归（契约七节 C1/C2/C5；H2 真实 mapper）。 */
class LobbyRoomServiceTest {

    private DataAccess data;
    private LobbyRoomService rooms;
    private List<String> events;

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_room_test");
        rooms = new LobbyRoomService(data);
        events = new java.util.ArrayList<>();
        rooms.setEventSink((code, event, by, role) -> events.add(event + ":" + by + ":" + role));
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private String insertGlobalGame(String id) {
        data.mapper(GameMapper.class).insertFull(new GameFullRow(id, null, "共享游戏 " + id, id,
                null, null, null, null, 1L, false, Instant.now(), null, "manual", null, null, null, null, null));
        return id;
    }

    @Test
    void createRoomGeneratesSixDigitCodeAndValidatesGame() {
        insertGlobalGame("g1");
        Map<String, Object> created = rooms.create(7L, "g1", "NES");
        String code = String.valueOf(created.get("code"));
        assertTrue(code.matches("\\d{6}"), "房间码必须为 6 位数字: " + code);
        int codeInt = Integer.parseInt(code);
        assertTrue(codeInt >= 100000 && codeInt <= 999999, "房间码范围 100000-999999");
        assertEquals("waiting", created.get("status"));
        assertEquals(7L, created.get("hostId"));
        assertEquals("共享游戏 g1", created.get("gameTitle"));

        // gameId 不存在 → 404
        assertThrows(ApiException.class, () -> rooms.create(7L, "no-such-game", null));
        // 他人私有游戏 → 404
        data.mapper(GameMapper.class).insertFull(new GameFullRow("g-private", 8L, "私人", "私人",
                null, null, null, null, 1L, false, Instant.now(), null, "manual", null, null, null, null, null));
        assertThrows(ApiException.class, () -> rooms.create(7L, "g-private", null));
    }

    @Test
    void joinFullRoomIsConflictAndHostIsIdempotent() {
        Map<String, Object> created = rooms.create(7L, null, null);
        String code = String.valueOf(created.get("code"));

        // host 自己 join → 幂等
        Map<String, Object> hostJoin = rooms.join(7L, code);
        assertEquals(7L, hostJoin.get("hostId"));

        // guest 进房
        Map<String, Object> joined = rooms.join(8L, code);
        assertEquals(8L, joined.get("guestId"));
        assertTrue(events.contains("join:8:guest"));

        // 第三人 → 409 满员
        ApiException full = assertThrows(ApiException.class, () -> rooms.join(9L, code));
        assertEquals(ErrorCode.CONFLICT, full.code());

        // 同一 guest 重复 join → 幂等
        assertEquals(8L, rooms.join(8L, code).get("guestId"));

        // 不存在的码 → 404
        assertThrows(ApiException.class, () -> rooms.join(9L, "000000"));
    }

    @Test
    void readyFlowTransitionsToPlaying() {
        String code = String.valueOf(rooms.create(7L, null, null).get("code"));
        rooms.join(8L, code);

        rooms.ready(7L, code, true);
        Map<String, Object> mid = rooms.detail(9L, code);
        assertEquals("waiting", mid.get("status"), "单方 ready 不转 playing");
        assertEquals(true, mid.get("hostReady"));

        rooms.ready(8L, code, true);
        Map<String, Object> both = rooms.detail(9L, code);
        assertEquals("playing", both.get("status"), "双方 ready → playing");

        // guest 取消 ready → 回落 waiting
        rooms.ready(8L, code, false);
        assertEquals("waiting", rooms.detail(9L, code).get("status"));

        // 非成员 → 403
        assertThrows(ApiException.class, () -> rooms.ready(9L, code, true));
    }

    @Test
    void leaveKickEndSemantics() {
        String code = String.valueOf(rooms.create(7L, null, null).get("code"));
        rooms.join(8L, code);

        // 非成员 kick → 403；host 踢非 guest → 400
        assertThrows(ApiException.class, () -> rooms.kick(8L, code, 9L));
        assertThrows(ApiException.class, () -> rooms.kick(7L, code, 9L));

        rooms.kick(7L, code, 8L);
        Map<String, Object> afterKick = rooms.detail(9L, code);
        assertNull(afterKick.get("guestId"));
        assertEquals("waiting", afterKick.get("status"));
        assertTrue(events.contains("kick:7:host"));

        // guest 再进再离 → 回 waiting
        rooms.join(8L, code);
        rooms.leave(8L, code);
        assertEquals("waiting", rooms.detail(9L, code).get("status"));

        // host 离开 → ended
        rooms.leave(7L, code);
        assertEquals("ended", rooms.detail(9L, code).get("status"));

        // 非 host end → 403
        String code2 = String.valueOf(rooms.create(7L, null, null).get("code"));
        rooms.join(8L, code2);
        assertThrows(ApiException.class, () -> rooms.end(8L, code2));
        rooms.end(7L, code2);
        assertEquals("ended", rooms.detail(9L, code2).get("status"));
    }

    @Test
    void heartbeatAndLazyReap() {
        String code = String.valueOf(rooms.create(7L, null, null).get("code"));
        rooms.join(8L, code);

        // 心跳刷新
        Map<String, Object> beat = rooms.heartbeat(7L, code);
        assertNotNull(beat.get("lastHeartbeatAt"));
        // 非成员心跳 → 403
        assertThrows(ApiException.class, () -> rooms.heartbeat(9L, code));

        // 手工把心跳时间推到 31 分钟前 → 任何房间端点访问触发惰性回收
        data.inTx(() -> {
            try (java.sql.Connection conn = data.dataSource().getConnection();
                 java.sql.Statement st = conn.createStatement()) {
                st.executeUpdate("UPDATE hermitix_lobby.rooms SET last_heartbeat_at = DATEADD('MINUTE', -31, CURRENT_TIMESTAMP(6)) WHERE code = '" + code + "'");
            } catch (java.sql.SQLException failure) {
                throw new RuntimeException(failure);
            }
        });
        Map<String, Object> detail = rooms.detail(9L, code);
        assertEquals("ended", detail.get("status"), "超过 30 分钟无心跳应被惰性回收为 ended");
        // 回收后 join → 409
        assertThrows(ApiException.class, () -> rooms.join(9L, code));
    }

    @Test
    void listMineShowsOnlyActiveAndPeerInfo() {
        String code = String.valueOf(rooms.create(7L, null, null).get("code"));
        rooms.join(8L, code);
        String code2 = String.valueOf(rooms.create(7L, null, null).get("code"));
        rooms.leave(7L, code2);

        List<Map<String, Object>> mine = rooms.listMine(7L);
        assertEquals(1, mine.size(), "ended 房间不入列表");
        assertEquals(8L, mine.get(0).get("guestId"));
        List<Map<String, Object>> asGuest = rooms.listMine(8L);
        assertEquals(1, asGuest.size());
        assertEquals(7L, asGuest.get(0).get("hostId"));
    }
}
