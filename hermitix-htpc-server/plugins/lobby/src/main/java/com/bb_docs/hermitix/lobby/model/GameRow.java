package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** games 行（同步实体，LWW + 软删；user_id 可空：NULL=管理员全局目录，与请求者私有条目共同进入其快照）。 */
public record GameRow(
        String id,
        Long userId,
        String title,
        String normalizedTitle,
        String summary,
        String releaseDate,
        String coverUrl,
        Double rating,
        long version,
        boolean deleted,
        Instant updatedAt) {
}
