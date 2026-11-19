package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** tags 行（同步实体，标签字典多端一致；color 可空）。 */
public record TagRow(
        String id,
        long userId,
        String name,
        String color,
        long version,
        boolean deleted,
        Instant updatedAt) {
}
