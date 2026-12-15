package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** user_game_state 行（每用户游戏状态；不同步到 journal，契约 C8：rooms/user_game_state/devices 不写）。 */
public record UserGameStateRow(
        long userId,
        String gameId,
        String status,
        long playSeconds,
        Instant lastPlayedAt,
        long version,
        Instant updatedAt) {
}
