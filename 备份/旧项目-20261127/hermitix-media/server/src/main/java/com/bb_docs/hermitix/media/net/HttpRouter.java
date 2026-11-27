package com.bb_docs.hermitix.media.net;

import com.bb_docs.hermitix.media.db.mapper.CategoryMapper;
import com.bb_docs.hermitix.media.db.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.db.mapper.MediaLibraryMapper;
import com.bb_docs.hermitix.media.db.mapper.MediaMetadataMapper;
import com.bb_docs.hermitix.media.db.mapper.PlaybackMapper;
import com.bb_docs.hermitix.media.db.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.db.mapper.UserMapper;
import com.bb_docs.hermitix.media.model.Category;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaLibrary;
import com.bb_docs.hermitix.media.model.MediaMetadata;
import com.bb_docs.hermitix.media.model.PlaybackRecord;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import com.bb_docs.hermitix.media.model.User;
import com.bb_docs.hermitix.media.service.AuthService;
import com.bb_docs.hermitix.media.service.MediaKey;
import com.bb_docs.hermitix.media.service.MediaScanService;
import com.bb_docs.hermitix.media.service.StorageService;
import com.fasterxml.jackson.databind.JsonNode;
import io.netty.handler.codec.http.HttpMethod;
import software.amazon.awssdk.core.ResponseInputStream;
import software.amazon.awssdk.services.s3.model.GetObjectResponse;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder;

import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;

/** 请求路由：把 HTTP 请求分派到各业务服务 */
public final class HttpRouter {

    private static final Logger log = LoggerFactory.getLogger(HttpRouter.class);

    private final Services svc;

    public HttpRouter(Services svc) {
        this.svc = svc;
    }

    public Reply handle(HttpMethod method, String path, String query,
                        Map<String, List<String>> headers, byte[] body, String clientIp) {
        try {
            String p = path.startsWith("/") ? path.substring(1) : path;
            String[] segs = p.isEmpty() ? new String[0] : p.split("/");
            Map<String, String> q = parseQuery(query);

            Reply denied = authorize(segs, q, headers);
            if (denied != null) {
                return denied;
            }

            return switch (method.name()) {
                case "GET", "HEAD" -> get(segs, q, headers, method.name().equals("HEAD"));
                case "POST" -> post(segs, q, headers, body, clientIp);
                case "PUT" -> put(segs, body);
                case "DELETE" -> delete(segs, q);
                default -> Reply.error(405, "method_not_allowed", "不支持的请求方法");
            };
        } catch (IllegalArgumentException e) {
            return Reply.badRequest(e.getMessage());
        } catch (Exception e) {
            return Reply.error(500, "server_error", e.toString());
        }
    }

    /**
     * 访问控制：除 discover / health / auth 外的 /api 路径都需要有效 access_token。
     * 认证后端（Redis）不可用时返回 503，避免把故障误报为"未授权"。
     */
    private Reply authorize(String[] segs, Map<String, String> q, Map<String, List<String>> headers) {
        if (!svc.cfg.authRequired() || AuthGuard.isPublic(segs)) {
            return null;
        }
        String token = AuthGuard.tokenOf(headers, q);
        boolean ok;
        try {
            ok = svc.tokens.valid(token);
        } catch (Exception e) {
            return Reply.error(503, "auth_unavailable", "认证服务不可用（Redis）: " + e.getMessage());
        }
        return ok ? null : Reply.error(401, "unauthorized", "缺少或无效的 access_token");
    }

    // ---------------- GET / HEAD ----------------

    private Reply get(String[] segs, Map<String, String> q, Map<String, List<String>> headers, boolean head) {
        Map<String, String> p;

        // 内置 Web 播放页（浏览器直接访问服务端根路径）
        if (segs.length == 0 || (segs.length == 1 && "index.html".equals(segs[0]))) {
            return WebPage.index();
        }
        // 内置静态资源：离线托管的 hls.js（未放置则 404，页面自动回落 CDN）
        if (segs.length == 2 && "static".equals(segs[0]) && "hls.min.js".equals(segs[1])) {
            return WebPage.hls();
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "discover".equals(segs[1])) {
            return Reply.json(Map.of(
                    "service", "hermitix-media",
                    "version", "0.1.0",
                    "api", "/api",
                    "storage", "s3-compatible"));
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "categories".equals(segs[1])) {
            return Reply.json(svc.db.query(s -> svc.db.mapper(s, CategoryMapper.class).findAll()));
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "libraries".equals(segs[1])) {
            return Reply.json(svc.db.query(s -> svc.db.mapper(s, MediaLibraryMapper.class).findAll()));
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "media".equals(segs[1])) {
            return listMedia(q);
        }
        if (segs.length == 3 && "api".equals(segs[0]) && "metadata".equals(segs[1]) && "search".equals(segs[2])) {
            return metadataSearch(q);
        }
        if ((p = match("api/auth/pair/{id}", segs)) != null) {
            return pollPair(p.get("id"));
        }
        if ((p = match("api/media/{id}/stream", segs)) != null) {
            return streamMedia(p.get("id"), first(headers, "range"), head);
        }
        if ((p = match("api/media/{id}/metadata", segs)) != null) {
            return Reply.json(metadataOf(p.get("id")));
        }
        if ((p = match("api/media/{id}", segs)) != null) {
            String mediaId = p.get("id");
            MediaItem item = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(mediaId));
            return item == null ? Reply.notFound() : Reply.json(item);
        }
        // 转码 profile 列表：必须先于 api/transcode/{id} 匹配，否则 "profiles" 会被当作 taskId
        if (segs.length == 3 && "api".equals(segs[0]) && "transcode".equals(segs[1]) && "profiles".equals(segs[2])) {
            return Reply.json(svc.transcodeProfiles.list());
        }
        if ((p = match("api/transcode/{id}", segs)) != null) {
            String taskId = p.get("id");
            TranscodeTask t = svc.db.query(s -> svc.db.mapper(s, TranscodeMapper.class).findById(taskId));
            return t == null ? Reply.notFound() : Reply.json(t);
        }
        if (segs.length == 3 && "api".equals(segs[0]) && "playback".equals(segs[1]) && "history".equals(segs[2])) {
            String userId = q.getOrDefault("user_id", "local");
            int limit = intParam(q, "limit", 50);
            return Reply.json(svc.db.query(s -> svc.db.mapper(s, PlaybackMapper.class).history(userId, limit)));
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "health".equals(segs[1])) {
            return Reply.json(health());
        }
        return Reply.notFound();
    }

    private Reply listMedia(Map<String, String> q) {
        int page = Math.max(1, intParam(q, "page", 1));
        int size = Math.min(100, Math.max(1, intParam(q, "size", 20)));
        int offset = (page - 1) * size;
        String libraryId = q.get("library_id");
        String categoryId = q.get("category_id");

        boolean byCategory = categoryId != null && !categoryId.isBlank();
        boolean byLibrary = libraryId != null && !libraryId.isBlank();

        List<MediaItem> items = svc.db.query(s -> {
            MediaItemMapper m = svc.db.mapper(s, MediaItemMapper.class);
            if (byCategory) {
                return m.listByCategory(categoryId, size, offset);
            }
            if (byLibrary) {
                return m.listByLibrary(libraryId, size, offset);
            }
            return m.listRecent(size, offset);
        });
        long total = svc.db.query(s -> {
            MediaItemMapper m = svc.db.mapper(s, MediaItemMapper.class);
            if (byCategory) {
                return m.countByCategory(categoryId);
            }
            if (byLibrary) {
                return m.countByLibrary(libraryId);
            }
            return m.count();
        });
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("page", page);
        out.put("size", size);
        out.put("total", total);
        out.put("items", items);
        return Reply.json(out);
    }

    private Reply metadataSearch(Map<String, String> q) {
        String title = q.get("q");
        if (title == null || title.isBlank()) {
            return Reply.badRequest("缺少参数 q");
        }
        Integer year = q.containsKey("year") ? Integer.valueOf(q.get("year")) : null;
        return svc.metadata.search(title, year)
                .map(Reply::json)
                .orElseGet(() -> Reply.json(Map.of("results", List.of(), "configured", svc.metadata.configured())));
    }

    private Object metadataOf(String itemId) {
        MediaMetadata meta = svc.db.query(s -> svc.db.mapper(s, MediaMetadataMapper.class).findByItemId(itemId));
        return meta == null ? Map.of("item_id", itemId, "found", false)
                : Map.of("found", true, "metadata", meta);
    }

    private Map<String, Object> health() {
        long mediaCount = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).count());
        long activeJobs = svc.db.query(s -> svc.db.mapper(s, TranscodeMapper.class).countActive());
        long categories = svc.db.query(s -> {
            List<Category> all = svc.db.mapper(s, CategoryMapper.class).findAll();
            return (long) all.size();
        });
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("status", "up");
        m.put("media", mediaCount);
        m.put("categories", categories);
        m.put("activeTranscodeJobs", activeJobs);
        m.put("tmdbConfigured", svc.metadata.configured());
        return m;
    }

    private Reply pollPair(String pairId) {
        String result = svc.tokens.pollPair(pairId);
        if ("pending".equals(result)) {
            return Reply.json(Map.of("status", "pending"));
        }
        if ("expired".equals(result)) {
            return Reply.error(410, "pair_expired", "配对已过期，请重新生成二维码");
        }
        return Reply.json(Map.of("status", "bound", "access_token", result));
    }

    // ---------------- POST ----------------

    private Reply post(String[] segs, Map<String, String> q, Map<String, List<String>> headers, byte[] body, String clientIp) {
        Map<String, String> p;
        JsonNode json = Json.tree(body);

        if (segs.length == 3 && "api".equals(segs[0]) && "auth".equals(segs[1]) && "pair".equals(segs[2])) {
            if (!svc.tokens.allowRate("paircreate:" + clientIp, svc.cfg.pairCreateLimitPerMin())) {
                return Reply.error(429, "too_many_requests", "创建配对过于频繁，请稍后再试");
            }
            String pairId = svc.tokens.createPair();
            return Reply.created(Map.of(
                    "pair_id", pairId,
                    "qr_code_data", "hermitix://pair/" + pairId,
                    "expires_in", svc.cfg.pairTtlSeconds()));
        }
        if ((p = match("api/auth/pair/{id}/bind", segs)) != null) {
            if (!svc.tokens.allowRate("pairbind:" + clientIp, svc.cfg.pairBindLimitPerMin())) {
                return Reply.error(429, "too_many_requests", "绑定尝试过于频繁，请稍后再试");
            }
            String userId = json == null ? "" : json.path("user_id").asText("local");
            String token = svc.tokens.bindPair(p.get("id"), userId);
            if (token == null) {
                return Reply.error(410, "pair_expired", "配对不存在或已过期");
            }
            return Reply.json(Map.of("access_token", token, "expires_in_days", 7));
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "media".equals(segs[1])) {
            return createMedia(json);
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "categories".equals(segs[1])) {
            return createCategory(json);
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "libraries".equals(segs[1])) {
            return createLibrary(json);
        }
        if ((p = match("api/media/{id}/play", segs)) != null) {
            return play(p.get("id"));
        }
        if ((p = match("api/media/{id}/metadata/refresh", segs)) != null) {
            return refreshMetadata(p.get("id"));
        }
        if ((p = match("api/libraries/{id}/scan", segs)) != null) {
            return scanLibrary(p.get("id"), json);
        }
        // 新建自定义转码 profile：重名返回 409，非法 type/name 返回 400
        if (segs.length == 3 && "api".equals(segs[0]) && "transcode".equals(segs[1]) && "profiles".equals(segs[2])) {
            if (json == null) {
                return Reply.badRequest("缺少请求体");
            }
            try {
                TranscodeProfile created = svc.transcodeProfiles.create(
                        json.path("name").asText(null),
                        json.path("type").asText(null),
                        json.path("args").asText(null),
                        json.path("container_args").asText(null),
                        json.path("output_path").asText(null));
                if (created == null) {
                    return Reply.conflict("profile 名已存在");
                }
                return Reply.created(created);
            } catch (IllegalArgumentException e) {
                return Reply.badRequest(e.getMessage());
            }
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "transcode".equals(segs[1])) {
            if (json == null) {
                return Reply.badRequest("缺少请求体");
            }
            String itemId = json.path("item_id").asText(null);
            String profile = json.path("profile").asText("faststart");
            if (itemId == null || itemId.isBlank()) {
                return Reply.badRequest("缺少参数 item_id");
            }
            MediaItem exists = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(itemId));
            if (exists == null) {
                return Reply.notFound();
            }
            String taskId = svc.transcode.submit(itemId, profile);
            return Reply.created(Map.of("task_id", taskId, "profile", profile));
        }
        if (segs.length == 3 && "api".equals(segs[0]) && "playback".equals(segs[1]) && "record".equals(segs[2])) {
            return recordPlayback(json);
        }
        if (segs.length == 2 && "api".equals(segs[0]) && "feedback".equals(segs[1])) {
            String content = json == null ? "" : json.path("content").asText("");
            org.slf4j.LoggerFactory.getLogger("feedback").info("用户反馈: {}", content);
            return Reply.created(Map.of("status", "received"));
        }
        // 用户名密码登录（不含 Remember Me）
        if (segs.length == 3 && "api".equals(segs[0]) && "auth".equals(segs[1]) && "login".equals(segs[2])) {
            if (json == null) {
                return Reply.badRequest("缺少请求体");
            }
            String username = json.path("username").asText(null);
            String password = json.path("password").asText(null);
            if (username == null || username.isBlank() || password == null || password.isBlank()) {
                return Reply.badRequest("缺少用户名或密码");
            }
            String token = svc.auth.login(username, password);
            if (token == null) {
                return Reply.error(401, "invalid_credentials", "用户名或密码错误");
            }
            return Reply.json(Map.of("access_token", token, "token_type", "Bearer", "expires_in", 604800));
        }
        // 用户名密码登录 + Remember Me
        if (segs.length == 3 && "api".equals(segs[0]) && "auth".equals(segs[1]) && "login_remember".equals(segs[2])) {
            if (json == null) {
                return Reply.badRequest("缺少请求体");
            }
            String username = json.path("username").asText(null);
            String password = json.path("password").asText(null);
            if (username == null || username.isBlank() || password == null || password.isBlank()) {
                return Reply.badRequest("缺少用户名或密码");
            }
            AuthService.AuthResult result = svc.auth.loginWithRemember(username, password);
            if (result == null) {
                return Reply.error(401, "invalid_credentials", "用户名或密码错误");
            }
            return Reply.json(Map.of(
                    "access_token", result.accessToken(),
                    "remember_token", result.rememberCookie(),
                    "token_type", "Bearer",
                    "expires_in", 604800
            ));
        }
        // 刷新 Access Token（用于 Remember Me 自动登录）
        if (segs.length == 3 && "api".equals(segs[0]) && "auth".equals(segs[1]) && "refresh".equals(segs[2])) {
            if (json == null) {
                return Reply.badRequest("缺少请求体");
            }
            String rememberToken = json.path("remember_token").asText(null);
            if (rememberToken == null || rememberToken.isBlank()) {
                return Reply.badRequest("缺少 remember_token");
            }
            String newToken = svc.auth.refreshByRememberToken(rememberToken);
            if (newToken == null) {
                return Reply.error(401, "invalid_remember_token", "Remember Token 无效或已过期");
            }
            return Reply.json(Map.of("access_token", newToken, "token_type", "Bearer", "expires_in", 604800));
        }
        // 登出
        if (segs.length == 3 && "api".equals(segs[0]) && "auth".equals(segs[1]) && "logout".equals(segs[2])) {
            String accessToken = null;
            String rememberToken = null;
            if (json != null) {
                accessToken = json.path("access_token").asText(null);
                rememberToken = json.path("remember_token").asText(null);
            }
            // 也支持从 Header 读取
            if (accessToken == null) {
                List<String> authHeader = headers.get("authorization");
                if (authHeader != null && !authHeader.isEmpty()) {
                    String auth = authHeader.get(0);
                    if (auth.startsWith("Bearer ")) {
                        accessToken = auth.substring(7);
                    }
                }
            }
            if (rememberToken == null) {
                List<String> cookieHeader = headers.get("cookie");
                if (cookieHeader != null && !cookieHeader.isEmpty()) {
                    for (String cookie : cookieHeader) {
                        if (cookie.contains("remember_token=")) {
                            rememberToken = cookie.split("remember_token=")[1].split(";")[0].trim();
                            break;
                        }
                    }
                }
            }
            svc.auth.logout(accessToken, rememberToken);
            return Reply.json(Map.of("status", "logged_out"));
        }
        // Remember Me 自动登录（通过 Cookie 或 Body 传 remember_token）
        if (segs.length == 3 && "api".equals(segs[0]) && "auth".equals(segs[1]) && "auto_login".equals(segs[2])) {
            String rememberToken = null;
            if (json != null) {
                rememberToken = json.path("remember_token").asText(null);
            }
            if (rememberToken == null || rememberToken.isBlank()) {
                List<String> cookieHeader = headers.get("cookie");
                if (cookieHeader != null) {
                    for (String cookie : cookieHeader) {
                        if (cookie.contains("remember_token=")) {
                            rememberToken = cookie.split("remember_token=")[1].split(";")[0].trim();
                            break;
                        }
                    }
                }
            }
            if (rememberToken == null || rememberToken.isBlank()) {
                return Reply.error(401, "missing_remember_token", "缺少 Remember Token");
            }
            String newToken = svc.auth.refreshByRememberToken(rememberToken);
            if (newToken == null) {
                return Reply.error(401, "invalid_remember_token", "Remember Token 无效或已过期");
            }
            return Reply.json(Map.of("access_token", newToken, "token_type", "Bearer", "expires_in", 604800));
        }
        // 用户注册
        if (segs.length == 3 && "api".equals(segs[0]) && "auth".equals(segs[1]) && "register".equals(segs[2])) {
            if (json == null) {
                return Reply.badRequest("缺少请求体");
            }
            String username = json.path("username").asText(null);
            String password = json.path("password").asText(null);
            String email = json.path("email").asText(null);
            if (username == null || username.isBlank() || password == null || password.isBlank()) {
                return Reply.badRequest("缺少用户名或密码");
            }
            if (username.length() < 3 || username.length() > 64) {
                return Reply.badRequest("用户名长度需在 3-64 字符之间");
            }
            if (password.length() < 8) {
                return Reply.badRequest("密码长度至少 8 位");
            }
            String normalized = username.trim().toLowerCase(Locale.ROOT);
            if (!normalized.matches("[a-z0-9][a-z0-9_.\\-]{0,62}")) {
                return Reply.badRequest("用户名只能含小写字母/数字/._-，且以字母或数字开头");
            }
            if (svc.db.query(s -> s.getMapper(UserMapper.class).findByUsername(normalized)) != null) {
                return Reply.error(409, "username_exists", "用户名已存在");
            }
            if (email != null && !email.isBlank() && svc.db.query(s -> s.getMapper(UserMapper.class).findByEmail(email)) != null) {
                return Reply.error(409, "email_exists", "邮箱已被注册");
            }
            User user = new User();
            user.setId(UUID.randomUUID().toString());
            user.setUsername(normalized);
            user.setPasswordHash(new BCryptPasswordEncoder(12).encode(password));
            user.setEmail(email);
            user.setCreatedAt(LocalDateTime.now());
            user.setUpdatedAt(LocalDateTime.now());
            svc.db.tx(s -> s.getMapper(UserMapper.class).insert(user));
            log.info("新用户注册: {}", normalized);
            return Reply.created(Map.of("user_id", user.getId(), "username", user.getUsername()));
        }
        return Reply.notFound();
    }

    /** 扫描媒体库：把对象存储前缀下的视频登记入库（同步执行，返回统计） */
    private Reply scanLibrary(String libraryId, JsonNode json) {
        MediaLibrary lib = svc.db.query(s -> svc.db.mapper(s, MediaLibraryMapper.class).findById(libraryId));
        if (lib == null) {
            return Reply.notFound();
        }
        String prefix = json == null ? null : json.path("prefix").asText(lib.getStoragePath());
        int limit = json != null && json.path("limit").isNumber() ? json.path("limit").asInt() : svc.cfg.scanLimit();
        try {
            MediaScanService.Result r = svc.scan.scan(libraryId, prefix, limit);
            return Reply.json(Map.of(
                    "status", "completed",
                    "library_id", libraryId,
                    "prefix", r.prefix(),
                    "scanned", r.scanned(),
                    "added", r.added(),
                    "refreshed", r.refreshed(),
                    "skipped", r.skipped()));
        } catch (software.amazon.awssdk.core.exception.SdkException e) {
            return Reply.error(503, "storage_unavailable", "对象存储不可用: " + e.getMessage());
        }
    }

    private Reply createMedia(JsonNode json) {
        if (json == null) {
            return Reply.badRequest("缺少请求体");
        }
        String objectKey = json.path("object_key").asText(null);
        if (objectKey == null || objectKey.isBlank()) {
            return Reply.badRequest("缺少参数 object_key");
        }
        MediaItem exists = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findByObjectKey(objectKey));
        if (exists != null) {
            return Reply.conflict("该文件已在媒体库中: " + objectKey);
        }
        String categoryId = textOrNull(json, "category_id");
        if (categoryId != null && svc.db.query(s -> svc.db.mapper(s, CategoryMapper.class).findById(categoryId)) == null) {
            return Reply.badRequest("分类不存在: " + categoryId);
        }
        MediaItem item = new MediaItem();
        item.setId(UUID.randomUUID().toString());
        item.setLibraryId(json.path("library_id").asText("default"));
        item.setCategoryId(categoryId);
        item.setObjectKey(objectKey);
        item.setFilePath(json.path("file_path").asText(null));
        item.setFileSize(json.path("file_size").isNumber() ? json.path("file_size").asLong() : null);
        item.setDuration(json.path("duration").isNumber() ? json.path("duration").asInt() : null);
        item.setCodecVideo(json.path("codec_video").asText(null));
        item.setCodecAudio(json.path("codec_audio").asText(null));
        item.setWidth(json.path("width").isNumber() ? json.path("width").asInt() : null);
        item.setHeight(json.path("height").isNumber() ? json.path("height").asInt() : null);
        item.setBitrate(json.path("bitrate").isNumber() ? json.path("bitrate").asInt() : null);
        item.setHashMd5(json.path("hash_md5").asText(null));
        item.setTitleRaw(json.path("title_raw").asText(objectKey));
        item.setCreatedAt(LocalDateTime.now());
        svc.db.tx(s -> svc.db.mapper(s, MediaItemMapper.class).insert(item));
        return Reply.created(item);
    }

    private Reply createCategory(JsonNode json) {
        if (json == null) {
            return Reply.badRequest("缺少请求体");
        }
        String name = json.path("name").asText(null);
        if (name == null || name.isBlank()) {
            return Reply.badRequest("缺少参数 name");
        }
        Category c = new Category();
        c.setId(UUID.randomUUID().toString());
        String parent = json.path("parent_id").asText(null);
        c.setParentId(parent == null || parent.isBlank() || "null".equals(parent) ? null : parent);
        c.setName(name);
        c.setIcon(json.path("icon").asText(null));
        c.setSort(json.path("sort").isNumber() ? json.path("sort").asInt() : 100);
        svc.db.tx(s -> svc.db.mapper(s, CategoryMapper.class).insert(c));
        return Reply.created(c);
    }

    private Reply createLibrary(JsonNode json) {
        if (json == null) {
            return Reply.badRequest("缺少请求体");
        }
        String name = json.path("name").asText(null);
        if (name == null || name.isBlank()) {
            return Reply.badRequest("缺少参数 name");
        }
        MediaLibrary lib = new MediaLibrary();
        lib.setId(UUID.randomUUID().toString());
        lib.setName(name);
        lib.setType(json.path("type").asText("movie"));
        lib.setStoragePath(json.path("storage_path").asText(null));
        lib.setScanCron(json.path("scan_cron").asText(null));
        lib.setCreatedAt(LocalDateTime.now());
        svc.db.tx(s -> svc.db.mapper(s, MediaLibraryMapper.class).insert(lib));
        return Reply.created(lib);
    }

    private Reply play(String itemId) {
        MediaItem item = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(itemId));
        if (item == null) {
            return Reply.notFound();
        }
        StorageService storage = svc.storage;
        String url = storage.presignGet(item.getObjectKey());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("media_id", item.getId());
        out.put("object_key", item.getObjectKey());
        out.put("size", item.getFileSize());
        out.put("url", url);
        out.put("proxy_url", "/api/media/" + item.getId() + "/stream");
        out.put("expires_at", Instant.now().plusSeconds(svc.cfg.s3PresignTtl()).toString());
        return Reply.json(out);
    }

    private Reply refreshMetadata(String itemId) {
        MediaItem item = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(itemId));
        if (item == null) {
            return Reply.notFound();
        }
        if (!svc.metadata.configured()) {
            return Reply.error(503, "tmdb_not_configured", "未配置 TMDB API Key（TMDB_API_KEY）");
        }
        Optional<MediaMetadata> hit = svc.metadata.search(titleOf(item), yearOf(item.getTitleRaw()));
        if (hit.isEmpty()) {
            return Reply.json(Map.of("item_id", itemId, "updated", false, "reason", "no_match"));
        }
        MediaMetadata meta = hit.get();
        meta.setItemId(itemId);
        svc.db.tx(s -> {
            MediaMetadataMapper m = svc.db.mapper(s, MediaMetadataMapper.class);
            if (m.findByItemId(itemId) == null) {
                m.insert(meta);
            } else {
                m.update(meta);
            }
        });
        return Reply.json(Map.of("item_id", itemId, "updated", true, "metadata", meta));
    }

    private Reply recordPlayback(JsonNode json) {
        if (json == null) {
            return Reply.badRequest("缺少请求体");
        }
        String itemId = json.path("item_id").asText(null);
        if (itemId == null || itemId.isBlank()) {
            return Reply.badRequest("缺少参数 item_id");
        }
        String userId = json.path("user_id").asText("local");
        PlaybackRecord existing = svc.db.query(s -> svc.db.mapper(s, PlaybackMapper.class).find(userId, itemId));
        if (existing == null) {
            PlaybackRecord r = new PlaybackRecord();
            r.setId(UUID.randomUUID().toString());
            r.setUserId(userId);
            r.setItemId(itemId);
            r.setPositionSeconds(json.path("position_seconds").isNumber()
                    ? json.path("position_seconds").asLong() : 0L);
            r.setDurationSeconds(json.path("duration_seconds").isNumber()
                    ? json.path("duration_seconds").asLong() : null);
            r.setLastPlayedAt(LocalDateTime.now());
            svc.db.tx(s -> svc.db.mapper(s, PlaybackMapper.class).insert(r));
            return Reply.created(r);
        }
        existing.setPositionSeconds(json.path("position_seconds").isNumber()
                ? json.path("position_seconds").asLong() : existing.getPositionSeconds());
        existing.setDurationSeconds(json.path("duration_seconds").isNumber()
                ? json.path("duration_seconds").asLong() : existing.getDurationSeconds());
        existing.setLastPlayedAt(LocalDateTime.now());
        svc.db.tx(s -> svc.db.mapper(s, PlaybackMapper.class).update(existing));
        return Reply.json(existing);
    }

    // ---------------- PUT / DELETE ----------------

    /** PUT /api/media/{id}：修改标题与分类归属（未提供的字段保持不变） */
    private Reply put(String[] segs, byte[] body) {
        Map<String, String> p;
        Map<String, String> profSeg;
        if ((profSeg = match("api/transcode/profiles/{id}", segs)) != null) {
            JsonNode pj = Json.tree(body);
            if (pj == null) {
                return Reply.badRequest("缺少请求体");
            }
            try {
                boolean ok = svc.transcodeProfiles.update(profSeg.get("id"),
                        pj.path("args").asText(null),
                        pj.path("container_args").asText(null),
                        pj.path("output_path").asText(null));
                if (!ok) {
                    return Reply.notFound();
                }
                return Reply.json(svc.transcodeProfiles.resolve(profSeg.get("id")));
            } catch (IllegalArgumentException e) {
                return Reply.badRequest(e.getMessage());
            }
        }
        if ((p = match("api/media/{id}", segs)) == null) {
            return Reply.notFound();
        }
        JsonNode json = Json.tree(body);
        if (json == null) {
            return Reply.badRequest("缺少请求体");
        }
        String itemId = p.get("id");
        MediaItem item = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(itemId));
        if (item == null) {
            return Reply.notFound();
        }
        String requestedTitle = textOrNull(json, "title_raw");
        String requestedCategory = item.getCategoryId();
        if (json.has("category_id")) {
            String target = textOrNull(json, "category_id");
            if (target != null && svc.db.query(s -> svc.db.mapper(s, CategoryMapper.class).findById(target)) == null) {
                return Reply.badRequest("分类不存在: " + target);
            }
            requestedCategory = target;
        }
        String finalTitle = requestedTitle;
        String finalCategory = requestedCategory;
        svc.db.tx(s -> svc.db.mapper(s, MediaItemMapper.class).updateMeta(itemId, finalTitle, finalCategory));
        MediaItem updated = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(itemId));
        return Reply.json(updated);
    }

    private Reply delete(String[] segs, Map<String, String> q) {
        Map<String, String> p;
        Map<String, String> delProfSeg;
        if ((delProfSeg = match("api/transcode/profiles/{id}", segs)) != null) {
            TranscodeProfile victim = svc.transcodeProfiles.resolve(delProfSeg.get("id"));
            if (victim == null) {
                return Reply.notFound();
            }
            if (victim.isBuiltin()) {
                return Reply.conflict("内置 profile 不可删除，仅可调整参数");
            }
            return svc.transcodeProfiles.delete(victim.getId()) ? Reply.empty(204) : Reply.notFound();
        }
        if ((p = match("api/categories/{id}", segs)) != null) {
            String categoryId = p.get("id");
            // 先解除归属，避免媒体条目指向已删除的分类
            svc.db.tx(s -> svc.db.mapper(s, MediaItemMapper.class).clearCategory(categoryId));
            Integer deleted = svc.db.query(s -> svc.db.mapper(s, CategoryMapper.class).deleteById(categoryId));
            if (deleted == null || deleted == 0) {
                return Reply.notFound();
            }
            return Reply.empty(204);
        }
        if ((p = match("api/media/{id}", segs)) != null) {
            String itemId = p.get("id");
            MediaItem item = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(itemId));
            if (item == null) {
                return Reply.notFound();
            }
            svc.db.tx(s -> svc.db.mapper(s, MediaItemMapper.class).deleteById(itemId));
            boolean purge = "true".equalsIgnoreCase(q.get("purge_object")) || "1".equals(q.get("purge_object"));
            if (purge) {
                try {
                    svc.storage.delete(item.getObjectKey());
                } catch (Exception e) {
                    return Reply.json(Map.of(
                            "status", "deleted",
                            "media_id", itemId,
                            "object_purged", false,
                            "warning", "对象删除失败: " + e.getMessage()));
                }
            }
            return Reply.json(Map.of("status", "deleted", "media_id", itemId, "object_purged", purge));
        }
        return Reply.notFound();
    }

    // ---------------- 视频流（核心） ----------------

    private Reply streamMedia(String itemId, String range, boolean head) {
        MediaItem item = svc.db.query(s -> svc.db.mapper(s, MediaItemMapper.class).findById(itemId));
        if (item == null) {
            return Reply.notFound();
        }
        StorageService storage = svc.storage;
        String key = item.getObjectKey();

        long size = storage.size(key);
        if (size < 0) {
            return Reply.error(404, "object_missing", "对象存储中不存在该文件: " + key);
        }

        com.bb_docs.hermitix.media.net.RangeSpec spec = RangeSpec.parse(range, size);
        if (range != null && !range.isBlank() && spec == null) {
            // 无法满足的 Range（seek 越界）
            return Reply.rangeNotSatisfiable(size);
        }
        String s3Range = spec == null ? null : spec.s3Header();
        if (head) {
            return Reply.headersOnly(spec == null ? 200 : 206, streamHeaders(spec, size, contentTypeFor(key)), size);
        }
        Map<String, String> base = streamHeaders(spec, size, contentTypeFor(key));
        Reply.StreamSource src = () -> {
            ResponseInputStream<GetObjectResponse> in = storage.openRange(key, s3Range);
            Map<String, String> h = new LinkedHashMap<>(base);
            String cr = in.response().contentRange();
            if (cr != null && !cr.isBlank()) {
                h.put("Content-Range", cr);
            }
            return new Reply.OpenedStream(in, h, in.response().contentLength());
        };
        return Reply.stream(spec == null ? 200 : 206, base, src);
    }

    private Map<String, String> streamHeaders(RangeSpec spec, long size, String contentType) {
        Map<String, String> h = new LinkedHashMap<>();
        h.put("Accept-Ranges", "bytes");
        h.put("Content-Type", contentType);
        if (spec != null) {
            h.put("Content-Range", spec.contentRange(size));
        }
        return h;
    }

    private String contentTypeFor(String key) {
        String k = key.toLowerCase(Locale.ROOT);
        if (k.endsWith(".mp4") || k.endsWith(".m4v")) return "video/mp4";
        if (k.endsWith(".mkv")) return "video/x-matroska";
        if (k.endsWith(".webm")) return "video/webm";
        if (k.endsWith(".avi")) return "video/x-msvideo";
        if (k.endsWith(".mov")) return "video/quicktime";
        if (k.endsWith(".m3u8")) return "application/x-mpegURL";
        if (k.endsWith(".ts")) return "video/mp2t";
        return "video/mp4";
    }

    private String titleOf(MediaItem item) {
        String raw = item.getTitleRaw();
        if (raw == null || raw.isBlank()) {
            raw = MediaKey.stem(item.getObjectKey());
        }
        return MediaKey.titleFrom(raw);
    }

    private Integer yearOf(String raw) {
        if (raw == null) {
            return null;
        }
        var m = java.util.regex.Pattern.compile("(19|20)\\d{2}").matcher(raw);
        if (m.find()) {
            return Integer.valueOf(m.group());
        }
        return null;
    }

    // ---------------- 工具 ----------------

    /** 取可空文本字段：字段缺失、null、"null"、空串都视为 null */
    private String textOrNull(JsonNode json, String field) {
        if (json == null || !json.has(field) || json.get(field).isNull()) {
            return null;
        }
        String v = json.get(field).asText(null);
        if (v == null) {
            return null;
        }
        String t = v.trim();
        return t.isEmpty() || "null".equalsIgnoreCase(t) ? null : t;
    }

    private int intParam(Map<String, String> q, String key, int def) {
        String v = q.get(key);
        if (v == null || v.isBlank()) {
            return def;
        }
        try {
            return Integer.parseInt(v.trim());
        } catch (NumberFormatException e) {
            return def;
        }
    }

    private String first(Map<String, List<String>> headers, String name) {
        List<String> v = headers.get(name.toLowerCase(Locale.ROOT));
        if (v == null || v.isEmpty()) {
            return null;
        }
        return v.get(0);
    }

    private Map<String, String> parseQuery(String query) {
        Map<String, String> out = new LinkedHashMap<>();
        if (query == null || query.isBlank()) {
            return out;
        }
        for (String kv : query.split("&")) {
            int i = kv.indexOf('=');
            if (i < 0) {
                continue;
            }
            String k = URLDecoder.decode(kv.substring(0, i), StandardCharsets.UTF_8);
            String v = URLDecoder.decode(kv.substring(i + 1), StandardCharsets.UTF_8);
            out.putIfAbsent(k, v);
        }
        return out;
    }

    /** 路径参数匹配：模式 "api/media/{id}" 匹配 ["api","media","x"] */
    private Map<String, String> match(String pattern, String[] segs) {
        String[] pp = pattern.split("/");
        if (pp.length != segs.length) {
            return null;
        }
        Map<String, String> params = null;
        for (int i = 0; i < pp.length; i++) {
            String a = pp[i];
            if (a.length() >= 3 && a.startsWith("{") && a.endsWith("}")) {
                if (params == null) {
                    params = new LinkedHashMap<>();
                }
                params.put(a.substring(1, a.length() - 1), segs[i]);
            } else if (!a.equals(segs[i])) {
                return null;
            }
        }
        return params;
    }
}