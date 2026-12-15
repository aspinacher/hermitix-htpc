package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.fasterxml.jackson.databind.JsonNode;

/**
 * FM-07 transfer-credential HTTP surface (storage-domain batch): /api/file/upload-url and
 * /api/file/download-url, admin-only (same adminGuard as the fm-console batch routes; 401 from
 * the auth guard, 403 otherwise).
 *
 * <p>Contract (reported): POST /api/file/upload-url {profile?, bucket?, prefix, fileName?, key?,
 * fileSize?} -> {key, bucket, profileId, url, method:PUT, expiresIn, expiresAt}; the client PUTs
 * the file bytes straight to S3 (zero server-side body relay, internal-boundary red line).
 * POST /api/file/download-url {profile?, bucket?, key} -> same shape with method:GET
 * (presigned GET is Range-friendly; S3 native). Credentials are bound to the profile bucket.
 */
public final class FmTransferEndpoints {

    private final PluginContext ctx;
    private final FmTransferService transfer;

    private FmTransferEndpoints(PluginContext ctx, FmTransferService transfer) {
        this.ctx = ctx;
        this.transfer = transfer;
    }

    public static void register(Router router, PluginContext ctx, FmTransferService transfer) {
        FmTransferEndpoints ep = new FmTransferEndpoints(ctx, transfer);
        Middleware admin = FmEndpoints.adminGuard(ctx);
        router.post("/api/file/upload-url", admin, ep::uploadUrl);
        router.post("/api/file/download-url", admin, ep::downloadUrl);
    }

    // ---------------------------------------------------------------- handlers

    private void uploadUrl(HttpExchange e) {
        JsonNode body = FmHttpSupport.body(e);
        e.response().json(200, transfer.uploadUrl(
                FmHttpSupport.text(body, "profile"),
                FmHttpSupport.text(body, "bucket"),
                FmHttpSupport.req(body, "prefix"),
                FmHttpSupport.text(body, "fileName"),
                FmHttpSupport.text(body, "key"),
                FmHttpSupport.longOrNull(body, "fileSize")));
    }

    private void downloadUrl(HttpExchange e) {
        JsonNode body = FmHttpSupport.body(e);
        e.response().json(200, transfer.downloadUrl(
                FmHttpSupport.text(body, "profile"),
                FmHttpSupport.text(body, "bucket"),
                FmHttpSupport.req(body, "key")));
    }
}
