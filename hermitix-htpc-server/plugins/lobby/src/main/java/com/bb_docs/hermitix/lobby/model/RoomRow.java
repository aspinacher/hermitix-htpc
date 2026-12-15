package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** rooms 行（C1 房间；C8：房间任何写不写 sync_journal、不建游戏实体）。 */
public record RoomRow(
        String id,
        String code,
        long hostId,
        Long guestId,
        String systemName,
        String gameId,
        String status,
        boolean hostReady,
        boolean guestReady,
        Instant createdAt,
        Instant updatedAt,
        Instant lastHeartbeatAt) {
}
