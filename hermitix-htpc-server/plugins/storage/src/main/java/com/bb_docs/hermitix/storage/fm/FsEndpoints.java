package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.PayloadTooLargeException;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

import java.io.IOException;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.Map;

/**
 * 文件管理域（A 版：浏览+下载）HTTP 面：/api/fs/** admin-only 只读端点。
 *
 * <ul>
 *   <li>GET /api/fs/list?path=…（缺省=浏览根）→ {path,root,rootMissing,truncated,entries[]}；</li>
 *   <li>GET /api/fs/download?path=… → 文件流（Content-Disposition attachment，RFC 5987 文件名）。</li>
 * </ul>
 *
 * <p>admin 守卫复用 {@link FmEndpoints#adminGuard}（storage profiles 同款先例：401 来自 auth guard，
 * 非 admin 403）。路径安全三层防护见 {@link FsBrowseService}（逃逸 403 可见错误，R2 禁静默）。
 * 尺寸上限=BodyReads.MAX_RAW_BYTES（128MB，D38 口径；宿主 raw 响应为 byte[] 语义，流式化属挂起架构债）。
 * 追加式注册：既有 /api/file/**、/api/storage/** 路由不变。
 */
public final class FsEndpoints {

    private final FsBrowseService fs;

    private FsEndpoints(FsBrowseService fs) {
        this.fs = fs;
    }

    /** 追加式注册入口：admin 守卫同款先例（FmEndpoints.adminGuard 复用）。 */
    public static void register(Router router, PluginContext ctx, FsBrowseService fs) {
        FsEndpoints ep = new FsEndpoints(fs);
        Middleware admin = FmEndpoints.adminGuard(ctx);
        router.get("/api/fs/list", admin, ep::list);
        router.get("/api/fs/download", admin, ep::download);
    }

    // ---------------------------------------------------------------- handlers

    private void list(HttpExchange e) {
        String path = e.request().queryParams().get("path");
        FsBrowseService.FsListResult result = fs.list(path);
        e.response().json(200, Map.of(
                "path", result.path(),
                "root", result.root(),
                "rootMissing", result.rootMissing(),
                "truncated", result.truncated(),
                "entries", result.entries()));
    }

    private void download(HttpExchange e) {
        String path = e.request().queryParams().get("path");
        if (path == null || path.isBlank()) {
            throw ApiException.badRequest("path 参数必填");
        }
        FsBrowseService.FsDownload file = fs.download(path);
        byte[] bytes;
        try {
            // 尺寸预检已在 download() 完成；此处有界读兜底（128MB 上限，超限 PayloadTooLarge → 413）
            bytes = BodyReads.readAllBytes(file.path());
        } catch (PayloadTooLargeException tooLarge) {
            throw tooLarge;
        } catch (IOException failure) {
            throw ApiException.internal("文件读取失败: " + failure.getMessage());
        }
        e.response().raw(200, contentTypeOf(file.name()), bytes,
                Map.of("Content-Disposition", contentDisposition(file.name())));
    }

    /** RFC 6266/5987：ASCII 回退 filename + filename*=UTF-8'' 百分号编码（中文文件名兼容）。 */
    static String contentDisposition(String name) {
        String safe = name == null ? "download" : name.replaceAll("[^\\x20-\\x7e]", "_").replace("\"", "'");
        String encoded = URLEncoder.encode(name == null ? "download" : name, StandardCharsets.UTF_8)
                .replace("+", "%20");
        return "attachment; filename=\"" + safe + "\"; filename*=UTF-8''" + encoded;
    }

    /** 按扩展名猜 Content-Type（与 LocalObjectEndpoints.contentTypeOf 同款小集合；未命中回落 octet-stream）。 */
    static String contentTypeOf(String name) {
        String lower = name == null ? "" : name.toLowerCase(Locale.ROOT);
        int dot = lower.lastIndexOf('.');
        String ext = dot < 0 ? "" : lower.substring(dot + 1);
        return switch (ext) {
            case "jpg", "jpeg" -> "image/jpeg";
            case "png" -> "image/png";
            case "gif" -> "image/gif";
            case "webp" -> "image/webp";
            case "bmp" -> "image/bmp";
            case "svg" -> "image/svg+xml";
            case "mp4" -> "video/mp4";
            case "mkv" -> "video/x-matroska";
            case "mov" -> "video/quicktime";
            case "webm" -> "video/webm";
            case "mp3" -> "audio/mpeg";
            case "m4a" -> "audio/mp4";
            case "flac" -> "audio/flac";
            case "wav" -> "audio/wav";
            case "ogg" -> "audio/ogg";
            case "pdf" -> "application/pdf";
            case "json" -> "application/json";
            case "zip" -> "application/zip";
            case "txt", "md" -> "text/plain; charset=utf-8";
            default -> "application/octet-stream";
        };
    }
}
