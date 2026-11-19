package com.bb_docs.hermitix.auth.model;

import java.time.Instant;

/** user_credentials 行（只读，record 即可）。 */
public record CredentialRow(long userId, String algo, String passwordHash, Instant updatedAt) {
}
