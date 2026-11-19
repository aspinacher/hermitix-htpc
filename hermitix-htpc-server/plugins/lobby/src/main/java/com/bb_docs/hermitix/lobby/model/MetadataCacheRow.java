package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** metadata_cache 行（Steam/封面等外部数据缓存，DB 有界 + TTL，修 L-16 无界缓存）。 */
public record MetadataCacheRow(
        String cacheKey,
        String source,
        String payload,
        String etag,
        Instant fetchedAt,
        Instant expiresAt) {
}
