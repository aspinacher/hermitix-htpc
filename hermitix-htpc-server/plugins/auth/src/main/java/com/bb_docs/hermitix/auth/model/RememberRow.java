package com.bb_docs.hermitix.auth.model;

import java.time.Instant;

/** remember_tokens 行（只读，record）。 */
public record RememberRow(String selector, String validatorHash, long userId, Instant expiresAt, Instant createdAt) {
}
