package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Locale;

/**
 * 第292轮：LOCAL 后端对象读取端点（数据面）：
 * GET /api/storage/local/object?profileId=<id>&key=<对象键>
 *
 * <p>认证沿用既有中间件口径（与 /api/storage/profiles** 管理 API 同款 admin guard：
 * 无凭据 401 / 非 admin 403）。对象键 sanitization 与写路径同口径（{@link LocalObjectKeys} +
 * {@link LocalStorageAccess#resolveObjectPath} 符号链接逃逸 403）。
 *
 * <p>404/403 语义与 S3 presign 消费方兼容口径（披露）：
 * <ul>
 *   <li>对象不存在 / 配置不存在 → 404（与 S3 presign 直链失效语义一致）；</li>
 *   <li>键逃逸/符号链接逃逸 → 403；</li>
 *   <li>与 S3 presign 的差异：本端点无签名、无 TTL、需既有认证（admin 会话）——
 *       域读取本地对象走此端点（LocalStorageAccess.presignGet 返回其等价 URL），
 *       而非 presign 式免认证直链；匿名直链场景不在本批范围。</li>
 * </ul>
 *
 * <p>尺寸守卫：{@link BodyReads#MAX_RAW_BYTES}（128MB，D38 口径）预检，超限 413。
 * 宿主 raw 响应为 byte[] 语义（完整流式化属 D38 挂起架构债，见 BodyReads 类注释）。
 */
public final class LocalObjectEndpoints {

    private final StorageProfiles profiles;

    private LocalObjectEndpoints(StorageProfiles profiles) {
        this.profiles = profiles;
    }

    /** 追加式注册入口：guard 同款先例（惰性 AuthService，401/403）。 */
    public static void register(Router router, PluginContext ctx, StorageProfiles profiles) {
        LocalObjectEndpoints ep = new LocalObjectEndpoints(profiles);
        Middleware admin = (exchange, chain) -> {
            AuthService auth = ctx.service(AuthService.class);
            if (auth == null) {
                throw ApiException.internal("auth-plugin not ready");
            }
            auth.guard().handle(exchange, authenticated -> {
                Principal p = auth.current();
                if (p == null || !p.hasRole("admin")) {
                    throw ApiException.forbidden("admin role required");
                }
                chain.proceed(authenticated);
            });
        };
        router.get("/api/storage/local/object", admin, ep::getObject);
    }

    private void getObject(HttpExchange e) {
        String profileId = e.request().queryParams().get("profileId");
        String key = e.request().queryParams().get("key");
        if (profileId == null || profileId.isBlank()) {
            throw ApiException.badRequest("profileId 参数必填");
        }
        if (key == null || key.isBlank()) {
            throw ApiException.badRequest("key 参数必填");
        }
        StorageProfile p = profiles.find(profileId)
                .orElseThrow(() -> ApiException.notFound("存储配置不存在: " + profileId));
        LocalStorageAccess access = profiles.localAccessOrNull(p);
        if (access == null) {
            throw ApiException.validation("配置非 LOCAL 类型（本端点仅供本地磁盘对象）: " + profileId);
        }
        // 键解析：白名单校验（422）+ 词法/符号链接逃逸防护（403）
        Path path = access.resolveObjectPath(key);
        if (!Files.isRegularFile(path)) {
            throw ApiException.notFound("对象不存在: " + key);
        }
        byte[] bytes;
        try {
            // 尺寸预检（Files.size）+ 有界读：超限 PayloadTooLargeException → 413
            bytes = BodyReads.readAllBytes(path);
        } catch (com.bb_docs.hermitix.server.api.http.PayloadTooLargeException tooLarge) {
            throw tooLarge;
        } catch (java.io.IOException failure) {
            throw ApiException.internal("本地对象读取失败: " + failure.getMessage());
        }
        e.response().raw(200, contentTypeOf(key), bytes);
    }

    /** 按扩展名猜 Content-Type（与 media/vision 同款小集合；未命中回落 octet-stream）。 */
    static String contentTypeOf(String key) {
        String lower = key == null ? "" : key.toLowerCase(Locale.ROOT);
        int dot = lower.lastIndexOf('.');
        String ext = dot < 0 ? "" : lower.substring(dot + 1);
        return switch (ext) {
            case "jpg", "jpeg" -> "image/jpeg";
            case "png" -> "image/png";
            case "gif" -> "image/gif";
            case "webp" -> "image/webp";
            case "bmp" -> "image/bmp";
            case "heic" -> "image/heic";
            case "heif" -> "image/heif";
            case "tiff", "tif" -> "image/tiff";
            case "avif" -> "image/avif";
            case "jxl" -> "image/jxl";
            case "svg" -> "image/svg+xml";
            case "mp4" -> "video/mp4";
            case "mkv" -> "video/x-matroska";
            case "mov" -> "video/quicktime";
            case "webm" -> "video/webm";
            case "ts" -> "video/mp2t";
            case "mp3" -> "audio/mpeg";
            case "m4a" -> "audio/mp4";
            case "flac" -> "audio/flac";
            case "wav" -> "audio/wav";
            case "ogg" -> "audio/ogg";
            case "pdf" -> "application/pdf";
            case "json" -> "application/json";
            case "txt", "md" -> "text/plain; charset=utf-8";
            default -> "application/octet-stream";
        };
    }
}