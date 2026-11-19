package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** sync_journal 行（游标日志）。user_id：0=全局目录事件（所有租户 pull 可见），>0=租户私有事件（L-4 修复）。 */
public record JournalRow(
        long id,
        long userId,
        String entity,
        String entityId,
        String op,
        long version,
        String payload,
        Instant updatedAt) {
}
