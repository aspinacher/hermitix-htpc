package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.model.RoomRow;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import com.bb_docs.hermitix.server.api.http.WsSession;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 房间 WS 信令（契约七节 C1-C8；/ws/room）。
 *
 * <p>WsSession 不暴露 query，房间码走首条 join-room 消息（握手仍经 ?token= 鉴权，照 /ws/sync 模式）。
 * <p>连接注册表 Map&lt;code, List&lt;WsSession&gt;&gt;（进程内）；断开即摘除并广播 presence。
 * <p>中继：signal（host↔guest 定向）、input（仅 guest→host，host 不回流）、state（host→guest+observer）、
 * ping/pong；observer 只读（不可发 signal/input/state）。
 * <p>C8：房间任何消息不写 sync_journal、不建游戏实体。
 */
public final class LobbyRoomWsHandler implements WsHandler, LobbyRoomService.EventSink {

    private static final Logger LOG = LoggerFactory.getLogger(LobbyRoomWsHandler.class);
    /** 房间快照含 Instant 时间戳：注册 JSR310 模块（宿主信封同口径，ISO-8601 字符串）。 */
    private static final ObjectMapper JSON = new ObjectMapper()
            .registerModule(new com.fasterxml.jackson.datatype.jsr310.JavaTimeModule());

    /** 会话在房间内的附着状态（键=sessionId）。 */
    record Attachment(String code, String role, String userId) {
    }

    private final AuthService auth;
    private final LobbyRoomService rooms;
    private final Map<String, List<WsSession>> byRoom = new ConcurrentHashMap<>();
    private final Map<String, Attachment> bySession = new ConcurrentHashMap<>();

    public LobbyRoomWsHandler(AuthService auth, LobbyRoomService rooms) {
        this.auth = auth;
        this.rooms = rooms;
    }

    // ---------------------------------------------------------------- WsHandler

    @Override
    public void onOpen(WsSession session) {
        String token = session.authToken();
        if (token == null || token.isBlank()) {
            session.close();
            return;
        }
        Principal principal;
        try {
            principal = auth.authenticate(token.trim());
        } catch (RuntimeException failure) {
            session.close();
            return;
        }
        session.setUserId(principal.userId());
    }

    @Override
    public void onMessage(WsSession session, String text) {
        if (text == null || text.isBlank()) {
            return;
        }
        JsonNode node;
        try {
            node = JSON.readTree(text);
        } catch (Exception failure) {
            sendError(session, "消息 JSON 解析失败");
            return;
        }
        String type = node.path("type").asText("");
        Attachment att = bySession.get(session.sessionId());
        if (att == null) {
            if (!"join-room".equals(type)) {
                sendError(session, "首条消息必须是 join-room");
                session.close();
                return;
            }
            handleJoin(session, node);
            return;
        }
        switch (type) {
            case "signal" -> handleSignal(att, session, node);
            case "input" -> handleInput(att, session, node);
            case "state" -> handleState(att, session, node);
            case "ping" -> session.send(frame("pong", Map.of("t", System.currentTimeMillis())));
            default -> LOG.debug("room ws 忽略未知消息类型: {}", type);
        }
    }

    @Override
    public void onClose(WsSession session) {
        Attachment att = bySession.remove(session.sessionId());
        if (att == null) {
            return;
        }
        List<WsSession> list = byRoom.get(att.code());
        if (list != null) {
            list.remove(session);
            if (list.isEmpty()) {
                byRoom.remove(att.code());
            }
        }
        broadcastPresence(att.code(), "leave", att.userId(), att.role(), null);
    }

    // ---------------------------------------------------------------- EventSink（REST 侧事件）

    @Override
    public void onRoomEvent(String code, String event, String byUserId, String role) {
        broadcastPresence(code, event, byUserId, role, null);
    }

    /** 房间当前连接数（测试/诊断用）。 */
    public int sessionCount(String code) {
        List<WsSession> list = byRoom.get(code);
        return list == null ? 0 : list.size();
    }

    // ---------------------------------------------------------------- 内部逻辑

    private void handleJoin(WsSession session, JsonNode node) {
        String code = node.path("code").asText(null);
        String role = node.path("role").asText(null);
        if (code == null || code.isBlank() || role == null || role.isBlank()) {
            sendError(session, "join-room 需要 code 与 role");
            session.close();
            return;
        }
        if (!role.equals("host") && !role.equals("guest") && !role.equals("observer")) {
            sendError(session, "role 必须为 host/guest/observer");
            session.close();
            return;
        }
        RoomRow room = rooms.findByCode(code.trim());
        if (room == null) {
            sendError(session, "房间不存在: " + code);
            session.close();
            return;
        }
        if ("ended".equals(room.status())) {
            sendError(session, "房间已结束");
            session.close();
            return;
        }
        String userId = session.userId();
        long uid;
        try {
            uid = Long.parseLong(userId);
        } catch (RuntimeException failure) {
            sendError(session, "会话身份异常");
            session.close();
            return;
        }
        if (role.equals("host") && room.hostId() != uid) {
            sendError(session, "与房间 host 不匹配");
            session.close();
            return;
        }
        if (role.equals("guest") && (room.guestId() == null || room.guestId() != uid)) {
            sendError(session, "与房间 guest 不匹配（需先经 REST join 进房）");
            session.close();
            return;
        }
        String trimmedCode = room.code();
        byRoom.computeIfAbsent(trimmedCode, k -> Collections.synchronizedList(new ArrayList<>())).add(session);
        bySession.put(session.sessionId(), new Attachment(trimmedCode, role, userId));
        Map<String, Object> joined = new LinkedHashMap<>();
        joined.put("type", "joined");
        joined.put("room", rooms.roomMap(room));
        session.send(write(joined));
        broadcastPresence(trimmedCode, "join", userId, role, session);
    }

    private void handleSignal(Attachment att, WsSession session, JsonNode node) {
        if (att.role().equals("observer")) {
            sendError(session, "observer 只读，不能发送 signal");
            return;
        }
        String to = node.path("to").asText(null);
        if (!"host".equals(to) && !"guest".equals(to)) {
            sendError(session, "signal 的 to 必须为 host 或 guest");
            return;
        }
        WsSession target = findSessionByRole(att.code(), to);
        if (target == null) {
            return;
        }
        Map<String, Object> frame = new LinkedHashMap<>();
        frame.put("type", "signal");
        frame.put("from", att.userId());
        frame.put("to", to);
        frame.put("data", node.get("data"));
        target.send(write(frame));
    }

    private void handleInput(Attachment att, WsSession session, JsonNode node) {
        // C4 输入转发：仅 guest→host；host 的 input 不回流，observer 不可发
        if (!att.role().equals("guest")) {
            return;
        }
        WsSession host = findSessionByRole(att.code(), "host");
        if (host == null) {
            return;
        }
        Map<String, Object> frame = new LinkedHashMap<>();
        frame.put("type", "input");
        frame.put("from", att.userId());
        frame.put("seq", node.get("seq"));
        frame.put("buttons", node.get("buttons"));
        if (node.has("axes")) {
            frame.put("axes", node.get("axes"));
        }
        frame.put("ts", node.get("ts"));
        host.send(write(frame));
    }

    private void handleState(Attachment att, WsSession session, JsonNode node) {
        // host 周期态 → guest + observer
        if (!att.role().equals("host")) {
            return;
        }
        Map<String, Object> frame = new LinkedHashMap<>();
        frame.put("type", "state");
        frame.put("from", att.userId());
        frame.put("frame", node.get("frame"));
        frame.put("seq", node.get("seq"));
        String payload = write(frame);
        for (WsSession peer : List.copyOf(byRoom.getOrDefault(att.code(), List.of()))) {
            if (peer == session) {
                continue;
            }
            Attachment peerAtt = bySession.get(peer.sessionId());
            if (peerAtt != null && (peerAtt.role().equals("guest") || peerAtt.role().equals("observer"))) {
                peer.send(payload);
            }
        }
    }

    private WsSession findSessionByRole(String code, String role) {
        for (WsSession peer : List.copyOf(byRoom.getOrDefault(code, List.of()))) {
            Attachment peerAtt = bySession.get(peer.sessionId());
            if (peerAtt != null && peerAtt.role().equals(role)) {
                return peer;
            }
        }
        return null;
    }

    /** presence 广播：exclude 非空时跳过该会话（join 时己方已收 joined）。 */
    void broadcastPresence(String code, String event, String by, String role, WsSession exclude) {
        Map<String, Object> frame = new LinkedHashMap<>();
        frame.put("type", "presence");
        frame.put("event", event);
        frame.put("by", by);
        frame.put("role", role);
        String payload = write(frame);
        for (WsSession peer : List.copyOf(byRoom.getOrDefault(code, List.of()))) {
            if (peer != exclude) {
                peer.send(payload);
            }
        }
    }

    private static void sendError(WsSession session, String message) {
        Map<String, Object> frame = new LinkedHashMap<>();
        frame.put("type", "error");
        frame.put("message", message);
        session.send(write(frame));
    }

    private static String frame(String type, Map<String, Object> extra) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("type", type);
        out.putAll(extra);
        return write(out);
    }

    private static String write(Object value) {
        try {
            return JSON.writeValueAsString(value);
        } catch (Exception failure) {
            throw new IllegalStateException("WS 消息序列化失败", failure);
        }
    }
}
