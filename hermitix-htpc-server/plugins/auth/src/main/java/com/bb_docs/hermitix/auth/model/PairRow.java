package com.bb_docs.hermitix.auth.model;

import java.time.Instant;

/** auth_pairs 行（只读，record）。 */
public record PairRow(String id, String status, Long boundUserId, Instant createdAt, Instant expiresAt,
                      Instant boundAt, String accessToken, String refreshToken) {
}
