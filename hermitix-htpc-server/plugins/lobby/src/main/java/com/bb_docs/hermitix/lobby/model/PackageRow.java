package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** packages 行（第二批包目录用，V1 先建表）。 */
public record PackageRow(
        String id,
        String name,
        String kind,
        String license,
        String publisher,
        String homepage,
        Instant createdAt) {
}
