package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** game_tags 行（关联实体，键 (game_id, tag_id)；服务端单调 version 策略，客户端 LWW 偏离已在 04 §5 备案）。 */
public record GameTagRow(
        String gameId,
        String tagId,
        long version,
        boolean deleted,
        Instant updatedAt) {
}
