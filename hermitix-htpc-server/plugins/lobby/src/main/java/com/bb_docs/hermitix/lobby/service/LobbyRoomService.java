package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.RoomMapper;
import com.bb_docs.hermitix.lobby.model.GameFullRow;
import com.bb_docs.hermitix.lobby.model.RoomRow;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.security.SecureRandom;
import java.time.Duration;
import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * 房间生命周期服务（契约七节 C1/C2/C5）。
 * <p>建房：6 位数字码（100000-999999，撞码重试 ≤10 次）；加入满员 409；
 * 双方 ready → playing；host 离开/主动 end → ended。
 * <p>C2 惰性回收：任何房间端点访问时把 now-last_heartbeat>30min 且未结束的房间置 ended，不起定时器。
 * <p>C8：房间任何写不写 sync_journal、不建游戏实体。
 * <p>REST 侧事件（join/leave/kick/ready/end）经 {@link EventSink} 通知 WS 信令层广播 presence。
 */
public final class LobbyRoomService {

    /** 房间事件出口（WS 层实现；广播 presence 用）。 */
    public interface EventSink {
        void onRoomEvent(String code, String event, String byUserId, String role);
    }

    /** 心跳超时（C2：30 分钟无心跳惰性回收）。 */
    public static final Duration HEARTBEAT_TIMEOUT = Duration.ofMinutes(30);

    /** 建房撞码重试上限（契约七节）。 */
    static final int CODE_RETRY_LIMIT = 10;

    private static final SecureRandom RANDOM = new SecureRandom();

    private final DataAccess data;
    private volatile EventSink sink;

    public LobbyRoomService(DataAccess data) {
        this.data = data;
    }

    public void setEventSink(EventSink sink) {
        this.sink = sink;
    }

    // ---------------------------------------------------------------- 建房与查询

    /** 建房：host=本人，status=waiting；gameId 提供时校验存在（全局或本人）。 */
    public Map<String, Object> create(long userId, String gameId, String systemName) {
        if (gameId != null && !gameId.isBlank()) {
            GameFullRow game = data.mapper(GameMapper.class).selectFullById(gameId.trim());
            if (game == null || game.deleted() || (game.userId() != null && game.userId() != userId)) {
                throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + gameId);
            }
        }
        RoomMapper mapper = data.mapper(RoomMapper.class);
        Instant now = Instant.now();
        for (int attempt = 0; attempt < CODE_RETRY_LIMIT; attempt++) {
            String code = randomCode();
            if (mapper.selectByCode(code) != null) {
                continue;
            }
            RoomRow row = new RoomRow(UUID.randomUUID().toString(), code, userId, null,
                    systemName == null || systemName.isBlank() ? null : systemName.trim(),
                    gameId == null || gameId.isBlank() ? null : gameId.trim(),
                    "waiting", false, false, now, now, now);
            try {
                mapper.insert(row);
                return roomMap(row);
            } catch (RuntimeException duplicate) {
                // uq_lobby_room_code 撞码（并发建房）→ 重试
            }
        }
        throw new ApiException(ErrorCode.INTERNAL, "房间码生成失败（撞码超过 " + CODE_RETRY_LIMIT + " 次）");
    }

    /** 本人参与（host 或 guest）且未结束的房间列表；含对端 userId、ready 态、gameTitle。 */
    public List<Map<String, Object>> listMine(long userId) {
        reapStale();
        List<Map<String, Object>> out = new ArrayList<>();
        for (RoomRow row : data.mapper(RoomMapper.class).selectActiveByUser(userId)) {
            out.add(roomMap(row));
        }
        return out;
    }

    /** 房间详情（C5 看板数据源）；码不存在 → 404。任何登录用户可见（观战口径 C7）。 */
    public Map<String, Object> detail(long userId, String code) {
        reapStale();
        RoomRow row = data.mapper(RoomMapper.class).selectByCode(requireCode(code));
        if (row == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "房间不存在: " + code);
        }
        return roomMap(row);
    }

    /** 按码取房间行（WS 信令层用；无可见性判定，不存在返回 null）。 */
    public RoomRow findByCode(String code) {
        if (code == null || code.isBlank()) {
            return null;
        }
        return data.mapper(RoomMapper.class).selectByCode(code.trim());
    }

    // ---------------------------------------------------------------- 进出与就绪

    /** guest 进房；满员 409；码不存在 404；本人已是 host 幂等返回。 */
    public Map<String, Object> join(long userId, String code) {
        reapStale();
        RoomRow room = requireRoom(code);
        if ("ended".equals(room.status())) {
            throw new ApiException(ErrorCode.CONFLICT, "房间已结束");
        }
        if (room.hostId() == userId) {
            return roomMap(room);
        }
        if (room.guestId() != null) {
            if (room.guestId() == userId) {
                return roomMap(room);
            }
            throw new ApiException(ErrorCode.CONFLICT, "房间已满");
        }
        data.mapper(RoomMapper.class).updateGuest(room.id(), userId, "waiting");
        fire(room.code(), "join", String.valueOf(userId), "guest");
        return roomMap(data.mapper(RoomMapper.class).selectByCode(room.code()));
    }

    /** 离开：guest → guest_id=null,status=waiting；host → status=ended。非参与者 → 403。 */
    public Map<String, Object> leave(long userId, String code) {
        reapStale();
        RoomRow room = requireRoom(code);
        RoomMapper mapper = data.mapper(RoomMapper.class);
        if (room.hostId() == userId) {
            mapper.updateStatus(room.id(), "ended");
            fire(room.code(), "end", String.valueOf(userId), "host");
        } else if (room.guestId() != null && room.guestId() == userId) {
            mapper.updateGuest(room.id(), null, "waiting");
            mapper.updateReady(room.id(), room.hostReady(), false);
            fire(room.code(), "leave", String.valueOf(userId), "guest");
        } else {
            throw new ApiException(ErrorCode.FORBIDDEN, "不是房间成员");
        }
        return roomMap(mapper.selectByCode(room.code()));
    }

    /** 踢 guest：仅 host；目标不在房间 → 400。 */
    public Map<String, Object> kick(long userId, String code, long targetUserId) {
        reapStale();
        RoomRow room = requireRoom(code);
        if (room.hostId() != userId) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅房主可踢人");
        }
        if (room.guestId() == null || room.guestId() != targetUserId) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "目标不在房间中");
        }
        RoomMapper mapper = data.mapper(RoomMapper.class);
        mapper.updateGuest(room.id(), null, "waiting");
        mapper.updateReady(room.id(), room.hostReady(), false);
        fire(room.code(), "kick", String.valueOf(userId), "host");
        return roomMap(mapper.selectByCode(room.code()));
    }

    /** 置自己的 ready；双方 ready → status=playing（单方取消则回落 waiting）。 */
    public Map<String, Object> ready(long userId, String code, boolean readyFlag) {
        reapStale();
        RoomRow room = requireRoom(code);
        String role;
        boolean hostReady = room.hostReady();
        boolean guestReady = room.guestReady();
        if (room.hostId() == userId) {
            role = "host";
            hostReady = readyFlag;
        } else if (room.guestId() != null && room.guestId() == userId) {
            role = "guest";
            guestReady = readyFlag;
        } else {
            throw new ApiException(ErrorCode.FORBIDDEN, "不是房间成员");
        }
        RoomMapper mapper = data.mapper(RoomMapper.class);
        mapper.updateReady(room.id(), hostReady, guestReady);
        if (hostReady && guestReady) {
            mapper.updateStatus(room.id(), "playing");
        } else if ("playing".equals(room.status())) {
            mapper.updateStatus(room.id(), "waiting");
        }
        fire(room.code(), "ready", String.valueOf(userId), role);
        return roomMap(mapper.selectByCode(room.code()));
    }

    /** 心跳：last_heartbeat_at=now；仅房间成员。 */
    public Map<String, Object> heartbeat(long userId, String code) {
        reapStale();
        RoomRow room = requireRoom(code);
        if (room.hostId() != userId && (room.guestId() == null || room.guestId() != userId)) {
            throw new ApiException(ErrorCode.FORBIDDEN, "不是房间成员");
        }
        RoomMapper mapper = data.mapper(RoomMapper.class);
        mapper.touchHeartbeat(room.id());
        return roomMap(mapper.selectByCode(room.code()));
    }

    /** 结束房间：仅 host。 */
    public Map<String, Object> end(long userId, String code) {
        reapStale();
        RoomRow room = requireRoom(code);
        if (room.hostId() != userId) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅房主可结束房间");
        }
        RoomMapper mapper = data.mapper(RoomMapper.class);
        mapper.updateStatus(room.id(), "ended");
        fire(room.code(), "end", String.valueOf(userId), "host");
        return roomMap(mapper.selectByCode(room.code()));
    }

    // ---------------------------------------------------------------- 惰性回收（C2）

    /** 惰性回收：任何房间端点访问时触发；last_heartbeat_at 超时的未结束房间置 ended。 */
    public int reapStale() {
        Instant cutoff = Instant.now().minus(HEARTBEAT_TIMEOUT);
        return data.mapper(RoomMapper.class).endStaleRooms(cutoff);
    }

    // ---------------------------------------------------------------- 内部工具

    private RoomRow requireRoom(String code) {
        RoomRow row = data.mapper(RoomMapper.class).selectByCode(requireCode(code));
        if (row == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "房间不存在: " + code);
        }
        return row;
    }

    private static String requireCode(String code) {
        if (code == null || code.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "房间码必填");
        }
        return code.trim();
    }

    private void fire(String code, String event, String by, String role) {
        EventSink current = sink;
        if (current != null) {
            try {
                current.onRoomEvent(code, event, by, role);
            } catch (RuntimeException failure) {
                // presence 广播失败不影响房间状态机
            }
        }
    }

    /** 房间视图：含对端 userId、ready 态、gameTitle、elapsedSec。 */
    Map<String, Object> roomMap(RoomRow row) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", row.id());
        out.put("code", row.code());
        out.put("status", row.status());
        out.put("hostId", row.hostId());
        out.put("guestId", row.guestId());
        out.put("systemName", row.systemName());
        out.put("gameId", row.gameId());
        out.put("gameTitle", gameTitleOf(row.gameId()));
        out.put("hostReady", row.hostReady());
        out.put("guestReady", row.guestReady());
        out.put("createdAt", row.createdAt());
        out.put("updatedAt", row.updatedAt());
        out.put("lastHeartbeatAt", row.lastHeartbeatAt());
        out.put("elapsedSec", row.createdAt() == null ? 0L
                : Duration.between(row.createdAt(), Instant.now()).getSeconds());
        return out;
    }

    private String gameTitleOf(String gameId) {
        if (gameId == null || gameId.isBlank()) {
            return null;
        }
        GameFullRow game = data.mapper(GameMapper.class).selectFullById(gameId);
        return game == null ? null : game.title();
    }

    static String randomCode() {
        return String.valueOf(100000 + RANDOM.nextInt(900000));
    }
}
