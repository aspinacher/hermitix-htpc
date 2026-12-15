package com.bb_docs.hermitix.lobby.model;

/** A8：模板绑定 package 的 release 视图（/api/emulators/templates/{id}/releases）。 */
public record TemplateReleaseRow(
        String packageId,
        String packageName,
        String version,
        String channel,
        String os,
        String arch,
        String format,
        String sha256,
        long size,
        String url) {
}
