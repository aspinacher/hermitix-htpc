package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.auth.JwtService;
import com.bb_docs.hermitix.server.config.Config;
import com.bb_docs.hermitix.server.http.Ctx;
import com.bb_docs.hermitix.server.http.Middlewares;
import com.bb_docs.hermitix.server.http.Router;
import com.bb_docs.hermitix.server.sync.SyncService;
import java.util.List;
import java.util.Map;

/// 路由装配（全局中间件 + 各资源端点）。
public final class Routes {
    private Routes() {}

    public static Router build(Config cfg, SyncService sync) {
        PackageRoutes.init(cfg);
        ScrapeRoutes.init(cfg);
        var router = new Router();
        var jwt = new JwtService(cfg.jwtSecret(), cfg.jwtAccessTtlSecs());

        router.use(Middlewares.requestId());
        router.use(Middlewares.rateLimit(cfg.rateLimitCapacity()));

        // public
        router.get("/healthz", HealthController::healthz);
        router.get("/api/meta/version", HealthController::metaVersion);
        router.get("/v3/api-docs", ctx -> {
            // OpenAPI 最小化文档（无 springdoc）
            ctx.json(200, Map.of(
                "openapi", "3.0.3",
                "info", Map.of("title", "hermitix-lobby server", "version", "0.1.0"),
                "paths", new java.util.LinkedHashMap<String, Object>(Map.ofEntries(
                    Map.entry("/healthz", Map.of("get", Map.of())),
                    Map.entry("/api/meta/version", Map.of("get", Map.of())),
                    Map.entry("/api/auth/register", Map.of("post", Map.of())),
                    Map.entry("/api/auth/login", Map.of("post", Map.of())),
                    Map.entry("/api/auth/refresh", Map.of("post", Map.of())),
                    Map.entry("/api/devices", Map.of("get", Map.of())),
                    Map.entry("/api/sync/push", Map.of("post", Map.of())),
                    Map.entry("/api/sync/pull", Map.of("get", Map.of())),
                    Map.entry("/api/catalog/packages", Map.of("get", Map.of())),
                    Map.entry("/api/emulators/templates", Map.of("get", Map.of())),
                    Map.entry("/api/steam/appdetails/{appid}", Map.of("get", Map.of())),
                    Map.entry("/api/admin/settings", Map.of("get", Map.of())),
                    Map.entry("/api/admin/users", Map.of("get", Map.of()))
                ))
            ));
        });
        // auth
        new AuthRoutes(jwt, cfg).register(router);
        // protected
        var auth = List.of(Middlewares.auth(jwt));
        router.get("/api/devices", auth, DeviceRoutes::list);
        router.delete("/api/devices/{id}", auth, DeviceRoutes::revoke);
        router.post("/api/sync/push", auth, (ctx) -> SyncRoutes.push(ctx, sync));
        router.get("/api/sync/pull", auth, (ctx) -> SyncRoutes.pull(ctx, sync));
        router.get("/api/catalog/packages", auth, PackageRoutes::catalog);
        router.get("/api/catalog/download/{releaseId}", auth, PackageRoutes::download);
        router.post("/api/admin/packages", auth, PackageRoutes::ensurePackage);
        router.get("/api/admin/packages", auth, PackageRoutes::listPackages);
        router.post("/api/admin/scrape/settings", auth, ScrapeRoutes::settings);
        router.get("/api/admin/scrape/settings", auth, ScrapeRoutes::settingsGet);
        router.get("/api/admin/scrape/match", auth, ScrapeRoutes::match);
        router.post("/api/admin/scrape/batch", auth, ScrapeRoutes::batchStart);
        router.get("/api/admin/scrape/batch", auth, ScrapeRoutes::batchStatus);
        router.post("/api/admin/scrape/batch/cancel", auth, ScrapeRoutes::batchCancel);
        router.get("/api/catalog/covers/{file}", auth, ScrapeRoutes::coverProxy);
        router.delete("/api/admin/packages/{id}", auth, PackageRoutes::deletePackage);
        router.post("/api/admin/packages/{id}/releases", auth, PackageRoutes::createRelease);
        router.put("/api/admin/packages/releases/{releaseId}/artifact", auth, PackageRoutes::uploadArtifact);
        router.get("/api/emulators/templates", auth, CatalogRoutes::emulatorTemplates);
        router.get("/api/steam/appdetails/{appid}", auth, CatalogRoutes::steamAppDetails);
        AdminRoutes.register(router, auth); // auth(401) + requireAdmin(403) 双层
        return router;
    }

}