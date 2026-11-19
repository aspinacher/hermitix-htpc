package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** favorites 行（同步实体，LWW + 软删）。 */
public record FavoriteRow(
        String id,
        long userId,
        String gameId,
        long version,
        boolean deleted,
        Instant updatedAt) {
}
