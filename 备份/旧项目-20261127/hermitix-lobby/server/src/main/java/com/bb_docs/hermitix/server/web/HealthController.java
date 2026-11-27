package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.http.Ctx;
import java.time.Instant;
import java.util.Map;

public final class HealthController {
    /// 与 pom.xml version 同步；发布脚本打 tag 时一并更新。
    public static final String VERSION = "0.1.21";

    /// 客户端版本对齐检查端点。
    public static void metaVersion(Ctx ctx) {
        ctx.json(200, java.util.Map.of("service", "hermitix-lobby-server", "version", VERSION));
    }
    private HealthController() {}

    public static void healthz(Ctx ctx) {
        ctx.json(200, Map.of("service", "hermitix-lobby-server", "time", Instant.now().toString(), "status", "ok"));
    }
}