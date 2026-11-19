package com.bb_docs.hermitix.auth.model;

import java.time.Instant;

/** sessions 行（只读，record）。 */
public record SessionRow(String id, long userId, String device, String accessJti, String refreshJti,
                         String refreshHash, Instant expiresAt, Instant createdAt, Instant updatedAt,
                         Instant revokedAt) {
}
