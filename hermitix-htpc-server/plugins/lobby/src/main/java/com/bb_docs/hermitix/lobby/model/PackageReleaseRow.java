package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/** package_releases 行（第二批包目录用，V1 先建表）。 */
public record PackageReleaseRow(
        String id,
        String packageId,
        String version,
        String channel,
        String os,
        String arch,
        String format,
        String sha256,
        long size,
        String url,
        String minAppVersion,
        Instant publishedAt) {
}
