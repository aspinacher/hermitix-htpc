package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** games 全列行（V2 游戏域扩展：资产字段；同步实体 GameRow 保持九列 wire 不动， Library 域用本行）。 */
public record GameFullRow(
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
        Instant updatedAt,
        String systemName,
        String source,
        String steamAppid,
        String romObjectKey,
        String romSha256,
        Long romSize,
        String romFormat) {
}
