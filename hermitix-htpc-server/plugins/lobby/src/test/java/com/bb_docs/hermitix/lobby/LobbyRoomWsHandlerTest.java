package com.bb_docs.hermitix.lobby;

import com.bb_docs.hermitix.data.DataAccess;
import com.bb_docs.hermitix.data.DataPluginConfig;
import com.bb_docs.hermitix.lobby.mapper.LobbyMappers;
import com.bb_docs.hermitix.lobby.service.LobbyRoomService;
import com.bb_docs.hermitix.lobby.service.LobbyRoomWsHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.WsSession;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 房间 WS 信令注册表回归（契约七节 C3/C4/C7）：假会话 + 真实房间服务（H2）。
 * 覆盖：join-room 校验、joined/presence、signal 定向中继、input 仅 guest→host、
 * state 仅 host→guest+observer、observer 只读、ping/pong、断开摘除广播。
 */
class LobbyRoomWsHandlerTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 测试 AuthService：token 形如 tok-<userId>。 */
    static final class StubAuth implements AuthService {
        @Override public Middleware guard() { return (e, chain) -> chain.proceed(e); }
        @Override public void setUserRole(String userId, String role) { }
        @Override public void setUserDisabled(String userId, boolean disabled) { }
        @Override public void resetUserPassword(String userId, String newPassword) { }
        @Override public Principal authenticate(String token) {
            if (token == null || !token.startsWith("tok-")) {
                throw new IllegalStateException("无效 token");
            }
            String userId = token.substring(4);
            return new Principal(userId, "u" + userId, Set.of(), Set.of(), "dev");
        }
        @Override public void requirePermission(String permission) { }
        @Override public Principal current() { return null; }
    }

    /** 假 WsSession：记录发送帧；close 由测试显式触发 onClose（模拟宿主生命周期）。 */
    final class FakeSession implements WsSession {
        final String sessionId;
        final List<String> sent = Collections.synchronizedList(new ArrayList<>());
        String authToken;
        String userId;
        boolean closed;

        FakeSession(String sessionId, String authToken) {
            this.sessionId = sessionId;
            this.authToken = authToken;
        }

        @Override public String sessionId() { return sessionId; }
        @Override public String authToken() { return authToken; }
        @Override public String userId() { return userId; }
        @Override public void setUserId(String userId) { this.userId = userId; }
        @Override public void send(String text) { sent.add(text); }
        @Override public void close() { closed = true; }

        List<JsonNode> frames() throws Exception {
            List<JsonNode> out = new ArrayList<>();
            for (String text : sent) {
                out.add(JSON.readTree(text));
            }
            return out;
        }

        JsonNode lastFrame() throws Exception {
            List<JsonNode> frames = frames();
            return frames.isEmpty() ? null : frames.get(frames.size() - 1);
        }

        long countType(String type) throws Exception {
            return frames().stream().filter(f -> type.equals(f.path("type").asText())).count();
        }
    }

    private DataAccess data;
    private LobbyRoomService rooms;
    private LobbyRoomWsHandler handler;

    @BeforeEach
    void setUp() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        data = DataAccess.start(DataPluginConfig.of("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1"));
        data.registerMappers(LobbyMappers.all());
        data.assertMappersRegistered(LobbyMappers.all());
        data.migrate(List.of("classpath:db/migration"), "flyway_schema_history_lobby_ws_test");
        rooms = new LobbyRoomService(data);
        handler = new LobbyRoomWsHandler(new StubAuth(), rooms);
        rooms.setEventSink(handler);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private FakeSession open(String token) {
        FakeSession session = new FakeSession("s-" + UUID.randomUUID(), token);
        handler.onOpen(session);
        return session;
    }

    private String createRoom(long hostId) {
        return String.valueOf(rooms.create(hostId, null, null).get("code"));
    }

    @Test
    void joinRoomValidatesRoleAgainstRoomRow() throws Exception {
        String code = createRoom(7L);

        // host 匹配 → joined + 房间快照
        FakeSession host = open("tok-7");
        handler.onMessage(host, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"host\"}");
        assertFalse(host.closed, "host 进房不得被关闭");
        JsonNode joined = host.lastFrame();
        assertEquals("joined", joined.path("type").asText());
        assertEquals(code, joined.path("room").path("code").asText());
        assertEquals(1, handler.sessionCount(code));

        // 非 host 冒充 host → error + close
        FakeSession fake = open("tok-8");
        handler.onMessage(fake, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"host\"}");
        assertEquals("error", fake.lastFrame().path("type").asText());
        assertTrue(fake.closed);

        // guest 未经 REST join → error + close；REST join 后可进
        FakeSession guest = open("tok-8");
        handler.onMessage(guest, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"guest\"}");
        assertTrue(guest.closed, "未经 REST join 的 guest 不得进房");
        rooms.join(8L, code);
        FakeSession guest2 = open("tok-8");
        handler.onMessage(guest2, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"guest\"}");
        assertFalse(guest2.closed);
        assertEquals("joined", guest2.lastFrame().path("type").asText());

        // host 收到 guest 加入的 presence
        JsonNode presence = host.frames().stream()
                .filter(f -> "presence".equals(f.path("type").asText()))
                .findFirst().orElse(null);
        assertNotNull(presence, "host 应收到 presence");
        assertEquals("join", presence.path("event").asText());
        assertEquals("guest", presence.path("role").asText());
    }

    @Test
    void firstMessageMustBeJoinRoom() throws Exception {
        FakeSession session = open("tok-7");
        handler.onMessage(session, "{\"type\":\"ping\"}");
        assertEquals("error", session.lastFrame().path("type").asText());
        assertTrue(session.closed, "首条非 join-room 应关闭");
    }

    @Test
    void signalRelayIsDirectedAndObserverCannotSend() throws Exception {
        String code = createRoom(7L);
        rooms.join(8L, code);
        FakeSession host = open("tok-7");
        handler.onMessage(host, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"host\"}");
        FakeSession guest = open("tok-8");
        handler.onMessage(guest, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"guest\"}");
        FakeSession observer = open("tok-9");
        handler.onMessage(observer, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"observer\"}");
        assertEquals(3, handler.sessionCount(code));

        // guest → host
        handler.onMessage(guest, "{\"type\":\"signal\",\"to\":\"host\",\"data\":{\"hello\":1}}");
        JsonNode hostGot = host.lastFrame();
        assertEquals("signal", hostGot.path("type").asText());
        assertEquals("8", hostGot.path("from").asText());
        assertEquals("host", hostGot.path("to").asText());
        assertEquals(1, hostGot.path("data").path("hello").asInt());

        // host → guest
        handler.onMessage(host, "{\"type\":\"signal\",\"to\":\"guest\",\"data\":\"hi\"}");
        assertEquals("signal", guest.lastFrame().path("type").asText());
        assertEquals("7", guest.lastFrame().path("from").asText());

        // observer 发 signal → error，且不得投递
        int hostCount = (int) host.countType("signal");
        handler.onMessage(observer, "{\"type\":\"signal\",\"to\":\"host\",\"data\":\"x\"}");
        assertEquals("error", observer.lastFrame().path("type").asText());
        assertEquals(hostCount, (int) host.countType("signal"), "observer 的 signal 不得投递");
    }

    @Test
    void inputOnlyGuestToHostAndStateOnlyHostToPeers() throws Exception {
        String code = createRoom(7L);
        rooms.join(8L, code);
        FakeSession host = open("tok-7");
        handler.onMessage(host, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"host\"}");
        FakeSession guest = open("tok-8");
        handler.onMessage(guest, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"guest\"}");
        FakeSession observer = open("tok-9");
        handler.onMessage(observer, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"observer\"}");

        // guest input → host（C4 输入转发）
        handler.onMessage(guest, "{\"type\":\"input\",\"seq\":42,\"buttons\":1,\"axes\":[0.5],\"ts\":123}");
        JsonNode input = host.lastFrame();
        assertEquals("input", input.path("type").asText());
        assertEquals("8", input.path("from").asText());
        assertEquals(42, input.path("seq").asInt());
        assertEquals(1, input.path("buttons").asInt());
        assertEquals(0.5, input.path("axes").get(0).asDouble());

        // host 的 input 不回流（guest 不得收到）
        int guestInputs = (int) guest.countType("input");
        handler.onMessage(host, "{\"type\":\"input\",\"seq\":1,\"buttons\":0}");
        assertEquals(guestInputs, (int) guest.countType("input"), "host input 不得回流");

        // host state → guest + observer
        handler.onMessage(host, "{\"type\":\"state\",\"frame\":99,\"seq\":7}");
        JsonNode guestState = guest.lastFrame();
        assertEquals("state", guestState.path("type").asText());
        assertEquals(99, guestState.path("frame").asInt());
        assertEquals("state", observer.lastFrame().path("type").asText());

        // guest state 不投递
        int observerStates = (int) observer.countType("state");
        handler.onMessage(guest, "{\"type\":\"state\",\"frame\":1,\"seq\":2}");
        assertEquals(observerStates, (int) observer.countType("state"), "guest state 不得投递");

        // ping → pong
        handler.onMessage(guest, "{\"type\":\"ping\"}");
        JsonNode pong = guest.lastFrame();
        assertEquals("pong", pong.path("type").asText());
        assertTrue(pong.has("t"));
    }

    @Test
    void disconnectRemovesSessionAndBroadcastsPresence() throws Exception {
        String code = createRoom(7L);
        rooms.join(8L, code);
        FakeSession host = open("tok-7");
        handler.onMessage(host, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"host\"}");
        FakeSession guest = open("tok-8");
        handler.onMessage(guest, "{\"type\":\"join-room\",\"code\":\"" + code + "\",\"role\":\"guest\"}");
        assertEquals(2, handler.sessionCount(code));

        handler.onClose(guest);
        assertEquals(1, handler.sessionCount(code), "断开即摘除");
        JsonNode leave = host.lastFrame();
        assertEquals("presence", leave.path("type").asText());
        assertEquals("leave", leave.path("event").asText());
        assertEquals("guest", leave.path("role").asText());

        // REST 侧事件（end）也广播 presence
        rooms.end(7L, code);
        JsonNode endEvent = host.lastFrame();
        assertEquals("presence", endEvent.path("type").asText());
        assertEquals("end", endEvent.path("event").asText());
    }

    @Test
    void invalidTokenClosesSession() {
        FakeSession session = new FakeSession("s-bad", "not-a-token");
        handler.onOpen(session);
        assertTrue(session.closed, "鉴权失败应直接关闭");
        FakeSession noToken = new FakeSession("s-none", null);
        handler.onOpen(noToken);
        assertTrue(noToken.closed);
    }
}
