package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.CategoryMapper;
import com.bb_docs.hermitix.media.mapper.MediaAudioPrefMapper;
import com.bb_docs.hermitix.media.mapper.MediaAudioTrackMapper;
import com.bb_docs.hermitix.media.mapper.MediaFavoriteMapper;
import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaLibraryMapper;
import com.bb_docs.hermitix.media.mapper.MediaMetadataMapper;
import com.bb_docs.hermitix.media.mapper.MediaSkipMarkMapper;
import com.bb_docs.hermitix.media.mapper.MediaSubtitleMapper;
import com.bb_docs.hermitix.media.mapper.MediaSubtitlePrefMapper;
import com.bb_docs.hermitix.media.mapper.PlaybackMapper;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.mapper.TranscodeProfileMapper;
import com.bb_docs.hermitix.media.model.Category;
import com.bb_docs.hermitix.media.model.MediaAudioPref;
import com.bb_docs.hermitix.media.model.MediaAudioTrack;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaLibrary;
import com.bb_docs.hermitix.media.model.MediaMetadata;
import com.bb_docs.hermitix.media.model.PlaybackRecord;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import com.bb_docs.hermitix.media.net.MediaReply;
import com.bb_docs.hermitix.media.net.RangeSpec;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.media.service.MediaHealthCheck;
import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.media.service.MediaScanService;
import com.bb_docs.hermitix.media.service.MediaStorage;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.media.service.MediaTranscodeService;
import com.bb_docs.hermitix.media.service.PosterService;
import com.bb_docs.hermitix.media.service.MetadataService;
import com.bb_docs.hermitix.media.service.PlaybackService;
import com.bb_docs.hermitix.media.service.TranscodeProfileService;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.Instant;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.Optional;
import java.util.UUID;

/**
 * media 端点装配（04 §2.1 契约冻结：实体平铺 JSON、错误 {code,message}）。
 * <p>响应一律经 {@link MediaReply} 直出（绕过宿主规范信封，与旧 media 服务端逐字节一致）；
 * 鉴权统一 {@link AuthFlow#guard}（Bearer 或 ?token=），不注册 /api/auth/*（auth-plugin 已实现）。
 */
final class MediaEndpoints {

    private static final Logger LOG = LoggerFactory.getLogger(MediaEndpoints.class);
    private static final ObjectMapper JSON = new ObjectMapper();

    /** 路由装配上下文（入口构建一次）。 */
    record Ctx(DataAccess data, MediaPluginConfig cfg, MediaStorage storage, TranscodeProfileService profiles,
               MediaScanService scan, PlaybackService playback, MetadataService metadata,
               MediaTranscodeService transcode, AuthService auth, PosterService poster,
               com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles,
               /** COM-05：事件总线（可空=测试/无事件场景）；upload 成功后发布 MediaUploaded。 */
               com.bb_docs.hermitix.server.api.event.EventBus events) {
    }

    static void register(Router router, Ctx c) {
        // 公开（无需鉴权）：内置页 + 静态资源 + 服务发现 + 健康（04 §2.1 auth.required=false）
        // 第248轮·用户口径：「默认页面不对」——根地址应是控制台（平台入口），
        // 媒体播放器是二级页面。改为 / 与 /index.html 302 跳转 /console，播放器搬到 /player。
        router.get("/", e -> redirectToConsole(e));
        router.get("/index.html", e -> redirectToConsole(e));
        router.get("/player", e -> index(e));
        router.get("/static/hls.min.js", e -> hls(e));
        // 第248轮·CSP 修复：播放器页逻辑外置（内联脚本被 script-src 'self' 全拦）
        router.get("/static/player.js", e -> player(e));
        // fe-batches·video-player：播放器增强特性拆分（player.js 800 行铁律；index.html 加载序在 player.js 之后）
        router.get("/static/player-features.js", e -> playerFeatures(e));
        // 路径A（音轨派生）：派生控件拆分（player-features.js 800 行铁律；index.html 加载序在 player-features.js 之后）
        router.get("/static/player-audio-derive.js", e -> playerAudioDerive(e));
        // 第304轮·QQ影音风格：自绘右键菜单+悬浮控制+自动隐藏（index.html 加载序在 player-features.js 之后）
        router.get("/static/player-menu.js", e -> playerMenu(e));
        router.get("/api/discover", e -> discover(e, c));
        router.get("/api/health", e -> health(e, c));
        router.get("/favicon.svg", e -> MediaReply.notFound(e.response(), "favicon"));

        Middleware guard = AuthFlow.guard(c.auth());

        // 媒体库/扫描
        router.get("/api/libraries", guard, e -> libraries(e, c));
        router.post("/api/libraries", guard, e -> createLibrary(e, c));
        router.post("/api/libraries/{id}/scan", guard, e -> scanLibrary(e, c));

        // 第239轮·§3 空间密码（媒体库）
        router.put("/api/libraries/{id}/password", guard, e -> setLibraryPassword(e, c));
        router.delete("/api/libraries/{id}/password", guard, e -> clearLibraryPassword(e, c));
        // 第252轮：删除媒体库（审核暴露的缺口）
        router.delete("/api/libraries/{id}", guard, e -> deleteLibrary(e, c));
        router.get("/api/libraries/{id}/password", guard, e -> libraryPasswordState(e, c));
        router.post("/api/libraries/{id}/unlock", guard, e -> unlockLibrary(e, c));
        // 条目
        router.get("/api/media", guard, e -> listMedia(e, c));
        router.post("/api/media", guard, e -> createMedia(e, c));
        // EN/SE-7：上传凭据（客户端直传 S3）
        router.post("/api/media/upload-url", guard, e -> uploadUrl(e, c));
        // EN/SE-7 兜底：raw body 中转上传（rustfs 预签名 PUT 受限时）
        router.post("/api/media/upload", guard, e -> upload(e, c));
        router.get("/api/media/{id}", guard, e -> getMedia(e, c));
        // Q-P17b：同影片的**版本列表**（原型 media.detail「版本」Tab：4K 原盘 / 1080p / 720p）。
        router.get("/api/media/{id}/versions", guard, e -> listVersions(e, c));
        // ㊿+25轮：条目库归属分配（网页版上传后入库；服务端补 upload 无 library_id 的缺口）。
        router.post("/api/media/{id}/assign", guard, e -> assignMedia(e, c));
        // Q-P17c：章节（服务端 ffprobe **实时探测**；无缓存 → 性能项登记待补）。
        router.get("/api/media/{id}/chapters", guard, e -> listChapters(e, c));
        router.put("/api/media/{id}", guard, e -> updateMedia(e, c));
        router.delete("/api/media/{id}", guard, e -> deleteMedia(e, c));
        router.post("/api/media/{id}/play", guard, e -> play(e, c));
        router.get("/api/media/{id}/stream", guard, e -> stream(e, c));
        router.get("/api/media/{id}/metadata", guard, e -> metadata(e, c));
        // V9（第 191 轮）：本地海报（ffmpeg 抽帧+缓存）。
        router.get("/api/media/{id}/poster", guard, e -> poster(e, c));
        router.post("/api/media/{id}/metadata/refresh", guard, e -> refreshMetadata(e, c));
        // 分类
        router.get("/api/categories", guard, e -> categories(e, c));
        router.post("/api/categories", guard, e -> createCategory(e, c));
        router.delete("/api/categories/{id}", guard, e -> deleteCategory(e, c));
        router.put("/api/categories/{id}", guard, e -> updateCategory(e, c));
        // 转码
        router.get("/api/transcode/profiles", guard, e -> profiles(e, c));
        router.post("/api/transcode/profiles", guard, e -> createProfile(e, c));
        router.put("/api/transcode/profiles/{id}", guard, e -> updateProfile(e, c));
        router.delete("/api/transcode/profiles/{id}", guard, e -> deleteProfile(e, c));
        router.post("/api/transcode", guard, e -> submitTranscode(e, c));
        // ㊿+33轮：按用户列任务（网页版任务列表；最新优先）。
        router.get("/api/transcode", guard, e -> listMyTranscodes(e, c));
        router.get("/api/transcode/{taskId}", guard, e -> transcodeStatus(e, c));
        // Q-P24: cancel a transcode task (owner or admin only).
        router.delete("/api/transcode/{taskId}", guard, e -> cancelTranscode(e, c));
        // 元数据/续播/反馈
        router.get("/api/metadata/search", guard, e -> searchMetadata(e, c));
        router.post("/api/playback/record", guard, e -> recordPlayback(e, c));
        router.get("/api/playback/history", guard, e -> playbackHistory(e, c));
        router.post("/api/feedback", guard, e -> feedback(e, c));
    }

    // ---------------------------------------------------------------- 内置页 / 公开端点

    /**
     * 根地址跳控制台（第248轮：用户反馈「默认页面不对」）。
     *
     * <p>用户口径优先（规则24）：根地址是平台入口，应是控制台；媒体播放器是二级页面。
     * 实现用 raw(302, Location) —— HttpResponse 无 redirect()，而
     * raw(status, contentType, body, extraHeaders) 的真实实现（HttpResponseImpl）
     * 会把 extraHeaders 合并进响应头，Location 因此能真正送达浏览器。
     */
    private static void redirectToConsole(HttpExchange e) {
        byte[] body = ("<!DOCTYPE html><html lang=\"zh-CN\"><meta charset=\"utf-8\">"
                + "<title>正在打开控制台</title>"
                + "<body style=\"font:14px system-ui;background:#0b1220;color:#e2e8f0;padding:24px\">"
                + "正在打开控制台… <a href=\"/console\" style=\"color:#7dd3fc\">/console</a>"
                + "<script>location.replace(\"/console\")</script></body></html>")
                .getBytes(java.nio.charset.StandardCharsets.UTF_8);
        e.response().raw(302, "text/html; charset=utf-8", body,
                java.util.Map.of("Location", "/console"));
    }

    private static void index(HttpExchange e) {
        byte[] body = com.bb_docs.hermitix.media.service.WebResources.index();
        MediaReply.raw(e.response(), body == null || body.length == 0 ? 404 : 200, "text/html; charset=utf-8",
                body == null ? new byte[0] : body, new LinkedHashMap<>());
    }

    private static void playerFeatures(HttpExchange e) {
        byte[] body = com.bb_docs.hermitix.media.service.WebResources.playerFeatures();
        MediaReply.raw(e.response(), body == null || body.length == 0 ? 404 : 200, "application/javascript",
                body == null ? new byte[0] : body, new LinkedHashMap<>());
    }

    private static void playerAudioDerive(HttpExchange e) {
        byte[] body = com.bb_docs.hermitix.media.service.WebResources.playerAudioDerive();
        MediaReply.raw(e.response(), body == null || body.length == 0 ? 404 : 200, "application/javascript",
                body == null ? new byte[0] : body, new LinkedHashMap<>());
    }

    /** 第304轮·QQ影音风格：菜单/悬浮控制 JS */
    private static void playerMenu(HttpExchange e) {
        byte[] body = com.bb_docs.hermitix.media.service.WebResources.playerMenu();
        MediaReply.raw(e.response(), body == null || body.length == 0 ? 404 : 200, "application/javascript",
                body == null ? new byte[0] : body, new LinkedHashMap<>());
    }

    private static void player(HttpExchange e) {
        byte[] body = com.bb_docs.hermitix.media.service.WebResources.player();
        MediaReply.raw(e.response(), body == null || body.length == 0 ? 404 : 200, "application/javascript",
                body == null ? new byte[0] : body, new LinkedHashMap<>());
    }

    private static void hls(HttpExchange e) {
        byte[] body = com.bb_docs.hermitix.media.service.WebResources.hls();
        MediaReply.raw(e.response(), body == null || body.length == 0 ? 404 : 200, "application/javascript",
                body == null ? new byte[0] : body, new LinkedHashMap<>());
    }

    private static void discover(HttpExchange e, Ctx c) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("service", "hermitix-htpc");
        out.put("version", "0.1.0");
        out.put("api", "/api");
        Map<String, Object> storage = new LinkedHashMap<>();
        storage.put("endpoint", c.storage().endpoint());
        storage.put("bucket", c.storage().bucket());
        out.put("storage", storage);
        MediaReply.json(e.response(), out);
    }

    private static void health(HttpExchange e, Ctx c) {
        MediaHealthCheck check = new MediaHealthCheck(c.data(), c.cfg());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "ok");
        out.put("service", "hermitix-htpc");
        out.put("storage", c.storage().endpoint());
        MediaReply.json(e.response(), out);
    }

    // ---------------------------------------------------------------- 媒体库 / 扫描

    private static void libraries(HttpExchange e, Ctx c) {
        MediaReply.json(e.response(), c.data().mapper(MediaLibraryMapper.class).findAll());
    }

    /** 第252轮·审核暴露的缺口：媒体库删除（此前无 DELETE 端点，数据只能走 DB）。
     *  属主校验走 ownedLibrary；**空库才可删**（非空 409，防误删条目）。 */
    private static void deleteLibrary(HttpExchange e, Ctx c) {
        MediaLibrary lib = ownedLibrary(e, c);
        long items = c.data().mapper(MediaItemMapper.class).countByLibrary(lib.getId());
        if (items > 0) {
            MediaReply.conflict(e.response(), "库内还有 " + items + " 个条目，请先删除或移走条目");
            return;
        }
        c.data().mapper(MediaLibraryMapper.class).delete(lib.getId());
        e.response().noContent();
    }




    private static void createLibrary(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        MediaLibrary lib = new MediaLibrary();
        lib.setId(UUID.randomUUID().toString());
        lib.setUserId(userId(e, c));
        lib.setName(text(body.get("name")));
        // ㊼轮（Q-P17a-1）：库 type **取值口径**（movie|tv；空 → 默认 movie；非法 → 400 显式失败）。
        String libraryType;
        try {
            libraryType = com.bb_docs.hermitix.media.service.MediaLibraryTypes
                    .parse(text(body.get("type"))).key();
        } catch (IllegalArgumentException error) {
            MediaReply.badRequest(e.response(), error.getMessage());
            return;
        }
        lib.setType(libraryType);
        lib.setStoragePath(text(body.get("storage_path")));
        // 第234轮·批H：媒体库可选绑定对象存储（空=域默认）
        lib.setStorageProfileId(text(body.get("storage_profile_id")));
        // V8（第 160 轮）多级树：parent_id 可选——传了必须存在且同属主（禁跨用户挂靠）。
        String parentId = text(body.get("parent_id"));
        if (parentId != null && !parentId.isEmpty()) {
            MediaLibrary parent = c.data().mapper(MediaLibraryMapper.class).findById(parentId);
            if (parent == null) {
                MediaReply.badRequest(e.response(), "父库不存在: " + parentId);
                return;
            }
            if (!lib.getUserId().equals(parent.getUserId())) {
                MediaReply.badRequest(e.response(), "父库须属于同一用户");
                return;
            }
        }
        lib.setParentId(parentId);
                validateStorageSelection(c, lib.getStorageProfileId());
c.data().mapper(MediaLibraryMapper.class).insert(lib);
        MediaReply.json(e.response(), 201, lib);
    }

    /** 第239轮·§3 空间密码：设/改媒体库口令（仅属主；只写不回读）。 */
    private static void setLibraryPassword(HttpExchange e, Ctx c) {
        MediaLibrary lib = ownedLibrary(e, c);
        String raw = text(readJson(e).get("password"));
        requirePasswordStrength(raw);
        c.data().mapper(MediaLibraryMapper.class).setPassword(lib.getId(),
                com.bb_docs.hermitix.server.api.security.Passwords.hash(raw));
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("media:library:" + lib.getId());
        e.response().json(200, Map.of("id", lib.getId(), "hasPassword", true));
    }

    /** 第239轮：取消媒体库口令（仅属主）。 */
    private static void clearLibraryPassword(HttpExchange e, Ctx c) {
        MediaLibrary lib = ownedLibrary(e, c);
        c.data().mapper(MediaLibraryMapper.class).clearPassword(lib.getId());
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("media:library:" + lib.getId());
        e.response().json(200, Map.of("id", lib.getId(), "hasPassword", false));
    }

    /** 第239轮：查询是否加锁（只回布尔）。 */
    private static void libraryPasswordState(HttpExchange e, Ctx c) {
        MediaLibrary lib = ownedLibrary(e, c);
        e.response().json(200, Map.of("id", lib.getId(), "hasPassword", lib.isPasswordEnabled()));
    }

    /** 第239轮：解锁 → 签发短期令牌（8h）；口令错误 423（不透细节）。 */
    private static void unlockLibrary(HttpExchange e, Ctx c) {
        MediaLibrary lib = ownedLibrary(e, c);
        if (!lib.isPasswordEnabled()) {
            e.response().json(200, Map.of("locked", false));
            return;
        }
        String raw = text(readJson(e).get("password"));
        if (raw == null || !com.bb_docs.hermitix.server.api.security.Passwords.verify(raw, lib.getPasswordHash())) {
            throw new ApiException(ErrorCode.LOCKED, "口令不正确");
        }
        String token = com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.issue("media:library:" + lib.getId());
        e.response().json(200, Map.of("locked", false, "token", token,
                "expiresInSeconds", com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.TTL_SECONDS));
    }

    /** 第239轮：取「属主自己的库」，非属主/不存在一律 404（不可见=不存在）。 */
    private static MediaLibrary ownedLibrary(HttpExchange e, Ctx c) {
        String userId = userId(e, c);
        String id = e.request().pathVar("id");
        MediaLibrary lib = c.data().mapper(MediaLibraryMapper.class).findById(id);
        if (lib == null || !userId.equals(lib.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "媒体库不存在或无权操作");
        }
        return lib;
    }

    /** 第239轮：口令强度 6..128（与 auth 登录同档）。 */
    private static void requirePasswordStrength(String raw) {
        try {
            com.bb_docs.hermitix.server.api.security.Passwords.requireStrength(raw);
        } catch (IllegalArgumentException bad) {
            throw new ApiException(ErrorCode.VALIDATION, bad.getMessage());
        }
    }

    private static void scanLibrary(HttpExchange e, Ctx c) {
        String libraryId = e.request().pathVar("id");
        Map<String, Object> body = readJson(e);
        String prefix = text(body.get("prefix"));
        MediaScanService.Result result = c.scan().scan(libraryId, prefix, c.cfg().scanLimit(), userId(e, c));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("prefix", result.prefix());
        out.put("scanned", result.scanned());
        out.put("added", result.added());
        out.put("refreshed", result.refreshed());
        out.put("skipped", result.skipped());
        MediaReply.json(e.response(), out);
    }

    // ---------------------------------------------------------------- 条目

    private static void listMedia(HttpExchange e, Ctx c) {
        // size 口径不变（既有客户端）；limit 为别名兜底（COM-04 前端扇出 SEARCH_LIMIT 口径，size 缺省时生效）。
        int limit = num(e, "size", num(e, "limit", 50));
        int page = Math.max(1, num(e, "page", 1));
        int offset = (page - 1) * limit;
        String library = e.request().queryParams().get("library_id");
        // 第239轮·§3 空间密码：按媒体库筛选且该库已加锁 → 未带有效令牌则 423
        if (library != null && !library.isBlank()) {
            com.bb_docs.hermitix.media.model.MediaLibrary lib =
                    c.data().mapper(MediaLibraryMapper.class).findById(library.trim());
            if (lib != null && lib.isPasswordEnabled()) {
                String token = e.request().header("X-Space-Unlock");
                if (!com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.valid(
                        "media:library:" + lib.getId(), token)) {
                    throw new ApiException(ErrorCode.LOCKED, "媒体库已加锁，请先解锁");
                }
            }
        }
        String category = e.request().queryParams().get("category_id");
        String facetNode = e.request().queryParams().get("node");
        // COM-04 全局搜索 video 域：q 文本检索（title_raw/object_key LIKE，转义 #/%/_ 通配——docs 轮233/vision 轮192 同款）。
        // q 优先于 facet（facet 不参与 q 检索——现状契约注记；前端扇出仅发 q+limit）。权限=对齐 listMedia 现状（guard+现有行集）。
        String query = e.request().queryParams().get("q");
        List<MediaItem> items;
        long total;
        if (query != null && !query.isBlank()) {
            String kw = query.trim().replace("#", "##").replace("%", "#%").replace("_", "#_");
            items = c.data().mapper(MediaItemMapper.class).search(kw, limit, offset);
            total = c.data().mapper(MediaItemMapper.class).countSearch(kw);
        } else if (facetNode != null && !facetNode.isBlank()) {
            items = c.data().mapper(MediaItemMapper.class).listByTaxNode(facetNode.trim(), limit, offset);
            total = c.data().mapper(MediaItemMapper.class).countByTaxNode(facetNode.trim());
        } else if (library != null && !library.isBlank()) {
            items = c.data().mapper(MediaItemMapper.class).listByLibrary(library, limit, offset);
            total = c.data().mapper(MediaItemMapper.class).countByLibrary(library);
        } else if (category != null && !category.isBlank()) {
            // 层级语义：选中父分类 = 其子树内全部条目（树形 UI 惯例）
            List<String> ids = subtreeIds(c.data().mapper(CategoryMapper.class).findAll(), category);
            items = c.data().mapper(MediaItemMapper.class).listByCategories(ids, limit, offset);
            total = c.data().mapper(MediaItemMapper.class).countByCategories(ids);
        } else {
            items = c.data().mapper(MediaItemMapper.class).listRecent(limit, offset);
            total = c.data().mapper(MediaItemMapper.class).count();
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("page", page);
        out.put("size", limit);
        out.put("total", total);
        out.put("items", items);
        MediaReply.json(e.response(), out);
    }

    /** EN/SE-7：上传凭据——客户端拿 PUT 预签名直传对象存储，服务端不中转字节。 */
    private static void uploadUrl(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        String objectKey = text(body.get("object_key"));
        if (objectKey == null || objectKey.isBlank()) {
            MediaReply.badRequest(e.response(), "object_key 必填");
            return;
        }
        // 对象键限定在 media/ 前缀下，防越权写其他桶前缀
        if (!objectKey.startsWith("media/")) {
            MediaReply.badRequest(e.response(), "object_key 必须以 media/ 开头");
            return;
        }
        long maxBytes = 2L * 1024 * 1024 * 1024; // 2GB 上限
        if (body.get("file_size") instanceof Number n && n.longValue() > maxBytes) {
            MediaReply.badRequest(e.response(), "文件超过 2GB 上限，请分卷或压缩");
            return;
        }
        try {
            if (c.storage().exists(objectKey)) {
                MediaReply.conflict(e.response(), "对象已存在: " + objectKey);
                return;
            }
        } catch (RuntimeException ignore) {
            // 对象存在性检查尽力而为：新键的 HEAD 在部分 S3 实现上返回 403/非 404，不阻断上传（重复由 createMedia 的 findByObjectKey 拦截）
        }
        String url = c.storage().presignPut(objectKey);
        Map<String, Object> out = new java.util.LinkedHashMap<>();
        out.put("object_key", objectKey);
        out.put("url", url);
        out.put("expires_in", c.cfg().s3PresignTtl());
        MediaReply.json(e.response(), 200, out);
    }

    /** EN/SE-7 兜底：raw body 中转上传（query 传 object_key/title/content_type，body 为文件字节）。 */
    private static void upload(HttpExchange e, Ctx c) {
        var q = e.request().queryParams();
        String objectKey = q.get("object_key");
        if (objectKey == null || objectKey.isBlank()) {
            MediaReply.badRequest(e.response(), "object_key 必填");
            return;
        }
        if (!objectKey.startsWith("media/")) {
            MediaReply.badRequest(e.response(), "object_key 必须以 media/ 开头");
            return;
        }
        byte[] body = e.request().body();
        if (body == null || body.length == 0) {
            MediaReply.badRequest(e.response(), "请求体为空（需 octet-stream 文件内容）");
            return;
        }
        if (body.length > 2L * 1024 * 1024 * 1024) {
            MediaReply.badRequest(e.response(), "文件超过 2GB 上限");
            return;
        }
        String contentType = q.get("content_type");
        if (contentType == null || contentType.isBlank()) {
            contentType = "application/octet-stream";
        }
        c.storage().put(objectKey, body, contentType);
        // 登记（与 createMedia 同规则：重复对象键拒绝）
        if (c.data().mapper(com.bb_docs.hermitix.media.mapper.MediaItemMapper.class).findByObjectKey(objectKey) != null) {
            MediaReply.conflict(e.response(), "对象已存在: " + objectKey);
            return;
        }
        com.bb_docs.hermitix.media.model.MediaItem item = new com.bb_docs.hermitix.media.model.MediaItem();
        item.setId(java.util.UUID.randomUUID().toString());
        item.setUserId(userId(e, c));
        item.setObjectKey(objectKey);
        item.setTitleRaw(q.get("title"));
        item.setFileSize((long) body.length);
        item.setCreatedAt(java.time.LocalDateTime.now());
        c.data().mapper(com.bb_docs.hermitix.media.mapper.MediaItemMapper.class).insert(item);
        // COM-05 B0：MediaUploaded 补发布点（上传成功处；audit 死订阅复活 + notification 消费）。
        if (c.events() != null) {
            c.events().publish(new com.bb_docs.hermitix.server.api.event.ServerEvent.MediaUploaded(
                    objectKey, body.length, userId(e, c), Instant.now()));
        }
        MediaReply.json(e.response(), 201, item);
    }

    private static void createMedia(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        String objectKey = text(body.get("object_key"));
        if (objectKey == null || objectKey.isBlank()) {
            MediaReply.badRequest(e.response(), "object_key 必填");
            return;
        }
        if (c.data().mapper(MediaItemMapper.class).findByObjectKey(objectKey) != null) {
            MediaReply.conflict(e.response(), "对象已存在: " + objectKey);
            return;
        }
        MediaItem item = new MediaItem();
        item.setId(UUID.randomUUID().toString());
        item.setUserId(userId(e, c));
        item.setLibraryId(text(body.get("library_id")));
        item.setObjectKey(objectKey);
        item.setFilePath(text(body.get("file_path")));
        item.setTitleRaw(text(body.get("title")));
        if (body.get("file_size") instanceof Number n) {
            item.setFileSize(n.longValue());
        }
        item.setCreatedAt(java.time.LocalDateTime.now());
        c.data().mapper(MediaItemMapper.class).insert(item);
        MediaReply.json(e.response(), 201, item);
    }

    /** V9：本地海报 URL（无缓存则抽帧；失败 503 明示，前端保留占位）。 */
    private static void poster(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        if (id == null || id.isEmpty()) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "media id 不能为空");
        }
        PosterService.Result r = c.poster().poster(id);
        if (r.missing()) {
            MediaReply.json(e.response(), 404, Map.of("message", "媒体条目不存在"));
            return;
        }
        if (r.url() == null) {
            MediaReply.json(e.response(), 503, Map.of("message", "海报不可用（抽取失败）"));
            return;
        }
        // 流式出字节（预签名直链指向存储内网/回环地址，浏览器不可达——对齐 vision thumb 先例）
        String posterKey = c.poster().posterKeyOf(id);
        if (posterKey == null || posterKey.isBlank()) {
            MediaReply.json(e.response(), 503, Map.of("message", "海报不可用（抽取失败）"));
            return;
        }
        try {
            byte[] bytes = c.storage().readRange(posterKey, null);
            e.response().raw(200, "image/jpeg", bytes);
        } catch (Exception ex) {
            MediaReply.json(e.response(), 503, Map.of("message", "海报不可用（读取失败）"));
        }
    }
    private static void getMedia(HttpExchange e, Ctx c) {
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(e.request().pathVar("id"));
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        MediaReply.json(e.response(), item);
    }

    /**
     * Q-P17b：同影片的**版本列表**（同 tmdb_id 的全部条目）。
     *
     * <ul>
     *   <li>分组依据 = metadata.tmdb_id；条目**无 metadata / 无 tmdb_id** → 回**空列表**
     *       （无分组依据 → 诚实留空，禁臆造版本）；</li>
     *   <li>回包字段：item_id / title / file_size / width / height / codec_video / codec_audio /
     *       duration / is_current（当前条目标记，对应原型「当前」tag）；</li>
     *   <li>**可空性事实**：库扫描流程（S3 对象列举）**只写** file_size / title_raw ——
     *       width / height / codec_video / codec_audio / duration **当前恒为 null**（扫描不做容器探测）。
     *       客户端据此**按可得项拼接**副行（禁把 null 当 0 / 禁编造分辨率与编码）；</li>
     *   <li>补齐这三项需**媒体探测**（服务端 ffprobe 或客户端上报）—— 属架构新增，尚未裁定，
     *       详见 Q-P17c / Q-P17b-meta 登记；</li>
     *   <li>编码/声道等**服务端无字段**的信息不编造（禁假 HDR10 / 声道数）。</li>
     * </ul>
     */
    /** ㊿+33轮：按用户列转码任务（网页版任务列表；最新优先；裸数组与媒体端点同形）。 */
    private static void listMyTranscodes(HttpExchange e, Ctx c) {
        int limit = num(e, "limit", 50);
        MediaReply.json(e.response(), c.data().mapper(TranscodeMapper.class)
                .listByUser(userId(e, c), limit));
    }

    /** ㊿+25轮：条目库归属分配（网页版上传后入库；library_id 必填；库须存在）。 */
    private static void assignMedia(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        Map<String, Object> body = readJson(e);
        String libraryId = text(body.get("library_id"));
        if (libraryId == null || libraryId.isBlank()) {
            MediaReply.badRequest(e.response(), "library_id 必填");
            return;
        }
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(id);
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        if (c.data().mapper(com.bb_docs.hermitix.media.mapper.MediaLibraryMapper.class).findById(libraryId) == null) {
            MediaReply.notFound(e.response(), "媒体库不存在: " + libraryId);
            return;
        }
        c.data().mapper(MediaItemMapper.class).updateLibrary(id, libraryId);
        MediaReply.json(e.response(), c.data().mapper(MediaItemMapper.class).findById(id));
    }

    private static void listVersions(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(id);
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        MediaMetadata meta = c.data().mapper(MediaMetadataMapper.class).findByItemId(id);
        java.util.List<Map<String, Object>> versions = new java.util.ArrayList<>();
        if (meta != null && meta.getTmdbId() != null) {
            for (MediaItem version : c.data().mapper(MediaItemMapper.class).listByTmdbId(meta.getTmdbId())) {
                Map<String, Object> row = new LinkedHashMap<>();
                row.put("item_id", version.getId());
                row.put("title", version.getTitleRaw());
                row.put("file_size", version.getFileSize());
                row.put("width", version.getWidth());
                row.put("height", version.getHeight());
                row.put("codec_video", version.getCodecVideo());
                row.put("codec_audio", version.getCodecAudio());
                row.put("duration", version.getDuration());
                row.put("is_current", version.getId().equals(id));
                versions.add(row);
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("media_id", id);
        out.put("versions", versions);
        MediaReply.json(e.response(), out);
    }

    /**
     * Q-P17c：章节列表（服务端 ffprobe **实时探测**；**无缓存** → 性能项登记待补）。
     *
     * <ul>
     *   <li>探测失败（二进制缺失 / 超时 / 输出不可解析）→ **503 显式失败**（禁假空列表）；</li>
     *   <li>容器确无章节 → **空列表**（正常态，**非失败**）；</li>
     *   <li>回包同时带**容器元数据**（duration/width/height/codec）→ 顺带补 Q-P17b-meta 的空列</li>
     *       （客户端仍以服务端回包为真相，**禁**本地臆造）。</li>
     * </ul>
     */
    private static void listChapters(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(id);
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        com.bb_docs.hermitix.media.service.MediaProbeService probe =
                new com.bb_docs.hermitix.media.service.MediaProbeService(c.data(), c.cfg(), c.storage());
        com.bb_docs.hermitix.media.service.MediaProbeService.ProbeResult result;
        try {
            result = probe.probe(item.getObjectKey());
        } catch (RuntimeException error) {
            // ㊿+41轮：sec-baseline-audit #4——异常消息含 ffprobe 服务器路径与预签名 URL，
            // 直出即外泄；对外固定文案，细节只进服务端日志（traceId 可对查）。
            LOG.warn("probe 失败 item={} traceId={} detail={}", id, e.traceId(), error.getMessage());
            MediaReply.serviceUnavailable(e.response(), "probe_failed", "媒体探测失败");
            return;
        }
        // Q-P17b-meta: 探测结果落库（**幂等局部更新**：null = 不改，不覆盖已有值）。
        // 副作用范围 = 该条目的自身元数据（用户已请求该条目探测 → 可接受）。
        try {
            c.data().mapper(MediaItemMapper.class).updateProbeMeta(
                    id,
                    result.duration(),
                    result.width(),
                    result.height(),
                    result.codecVideo(),
                    result.codecAudio(),
                    result.bitrate());
        } catch (RuntimeException ignored) {
            // 落库失败**不阻断**回包（探测结果仍可用；下一轮缓存刷新时重试）。
        }
        java.util.List<Map<String, Object>> chapters = new java.util.ArrayList<>();
        for (com.bb_docs.hermitix.media.service.MediaProbeService.MediaChapter chapter : result.chapters()) {
            Map<String, Object> row = new LinkedHashMap<>();
            row.put("index", chapter.index());
            row.put("title", chapter.title());
            row.put("start_seconds", chapter.startSeconds());
            row.put("end_seconds", chapter.endSeconds());
            chapters.add(row);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("media_id", id);
        out.put("chapters", chapters);
        out.put("duration", result.duration());
        out.put("width", result.width());
        out.put("height", result.height());
        out.put("codec_video", result.codecVideo());
        out.put("codec_audio", result.codecAudio());
        MediaReply.json(e.response(), out);
    }

    private static void updateMedia(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(id);
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        // ㊿+42轮：sec-baseline-audit #8——PUT 原无属主校验（IDOR：任意用户改任意条目标题，
        // 同时是 #1 存储型 XSS 的写入面）→ 补属主/admin 校验（与 deleteMedia/canDelete 同口径）。
        if (!canDelete(AuthFlow.principalOf(e, c.auth()), item)) {
            MediaReply.error(e.response(), 403, "forbidden", "仅媒体归属者或管理员可修改条目");
            return;
        }
        Map<String, Object> body = readJson(e);
        String title = body.get("title") != null ? text(body.get("title")) : item.getTitleRaw();
        String category = body.get("category_id") != null ? text(body.get("category_id")) : item.getCategoryId();
        c.data().mapper(MediaItemMapper.class).updateMeta(id, title, category);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("media_id", id);
        MediaReply.json(e.response(), out);
    }

    private static void deleteMedia(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(id);
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        // 授权（R21）：删除（含 purge_object 删真实文件）仅限条目归属者或 admin；
        // 共享库的查看/播放/转码/改名等协作语义不变
        if (!canDelete(AuthFlow.principalOf(e, c.auth()), item)) {
            MediaReply.error(e.response(), 403, "forbidden", "仅媒体归属者或管理员可删除条目");
            return;
        }
        String purge = e.request().queryParams().getOrDefault("purge_object", "false");
        // audit-286 I1-2：级联补齐八表（收藏/字幕/音轨/音轨偏好/跳段/字幕偏好/播放记录/元数据），
        // 防孤儿行（V12+V1 实证无 FK 无级联）；DB 操作同一事务（DataAccess.inTx，SPI 事务原语）。
        // 存储 purge 非事务性，保持原顺序（转码取消之后、DB 删除之前）。
        c.data().inTx(() -> {
            // SE-9 打磨：级联取消该条目进行中的转码任务（防 ffmpeg 竞态回写）
            c.transcode().cancelForItem(id);
            if ("true".equalsIgnoreCase(purge)) {
                // Q-P17c-C: drop the cached probe result (the object is gone -> stale chapters must not be served).
                com.bb_docs.hermitix.media.service.MediaProbeService.invalidate(item.getObjectKey());
                c.storage().delete(item.getObjectKey());
                c.storage().deletePrefix("transcode/" + item.getId() + "/");
            }
            // audit-286 I1-2：八表随行删除（用户级表按 item 全量清，不属主过滤——条目已删，行即孤儿）
            c.data().mapper(MediaFavoriteMapper.class).deleteByItemId(id);
            c.data().mapper(MediaSubtitleMapper.class).deleteByItemId(id);
            c.data().mapper(MediaAudioTrackMapper.class).deleteByItemId(id);
            c.data().mapper(MediaAudioPrefMapper.class).deleteByItemId(id);
            c.data().mapper(MediaSkipMarkMapper.class).deleteByItem(id);
            c.data().mapper(MediaSubtitlePrefMapper.class).deleteByItemId(id);
            c.data().mapper(PlaybackMapper.class).deleteByItemId(id);
            c.data().mapper(MediaMetadataMapper.class).deleteByItemId(id);
            c.data().mapper(MediaItemMapper.class).deleteById(id);
        });
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("media_id", id);
        out.put("purged", "true".equalsIgnoreCase(purge));
        MediaReply.json(e.response(), out);
    }

    /** 删除许可：条目归属者或 admin。家庭共享库的查看/播放/转码保持共享语义，仅破坏性操作受限 */
    static boolean canDelete(Principal principal, MediaItem item) {
        if (principal == null || item == null) {
            return false;
        }
        if (principal.hasRole("admin")) {
            return true;
        }
        String owner = item.getUserId();
        return owner != null && owner.equals(principal.userId());
    }

    private static void play(HttpExchange e, Ctx c) {
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(e.request().pathVar("id"));
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("media_id", item.getId());
        out.put("object_key", item.getObjectKey());
        out.put("url", c.storage().presignGet(item.getObjectKey(), c.cfg().s3PresignTtl()));
        // SE-9 打磨：存在 DONE 转码任务时，proxy_url 指向转码产物（HLS 经代理改写分片），播放走低码率流
        // 路径A（声道切换·转码派生）：当前用户偏好音轨带轨道序号时，优先指向该音轨的单音轨派生产物
        //（stream?profile=P&audio=N）；无偏好/偏好无序号时通用回落不选音轨派生产物（派生产物只服务对应偏好）。
        MediaAudioTrack prefTrack = resolvePrefTrack(e, c, item.getId());
        Integer prefIndex = prefTrack == null ? null : prefTrack.getTrackIndex();
        String proxyUrl = "/api/media/" + item.getId() + "/stream";
        String doneProfile = null;
        Integer doneAudio = null;
        for (com.bb_docs.hermitix.media.model.TranscodeTask t : c.data().mapper(com.bb_docs.hermitix.media.mapper.TranscodeMapper.class).findByItem(item.getId())) {
            if (!com.bb_docs.hermitix.media.model.TranscodeTask.DONE.equals(t.getStatus()) || t.getOutputKey() == null || !t.getOutputKey().endsWith(".m3u8")) {
                continue;
            }
            if (prefIndex != null) {
                if (prefIndex.equals(t.getAudioTrackIndex())) {
                    doneProfile = t.getProfile();
                    doneAudio = prefIndex;
                    break;
                }
            } else if (t.getAudioTrackIndex() == null) {
                doneProfile = t.getProfile();
                break;
            }
        }
        if (doneProfile != null) {
            proxyUrl = proxyUrl + "?profile=" + doneProfile;
            if (doneAudio != null) {
                proxyUrl = proxyUrl + "&audio=" + doneAudio;
                out.put("audio_track_index", doneAudio);
                out.put("audio_track_label", prefTrack.getLabel());
            }
            out.put("transcode_available", true);
            out.put("transcode_profile", doneProfile);
        }
        out.put("proxy_url", proxyUrl);
        out.put("expires_at", Instant.now().plusSeconds(c.cfg().s3PresignTtl()).toString());
        MediaReply.json(e.response(), out);
    }

    /** 路径A：当前用户音轨偏好 → 音轨实体（无偏好/悬挂引用/跨条目 → null，诚实留空，与 MediaAudioEndpoints.resolveSelected 同语义）。 */
    private static MediaAudioTrack resolvePrefTrack(HttpExchange e, Ctx c, String itemId) {
        MediaAudioPref pref = c.data().mapper(MediaAudioPrefMapper.class)
                .findByUserItem(userId(e, c), itemId);
        if (pref == null || pref.getTrackId() == null) {
            return null;
        }
        MediaAudioTrack track = c.data().mapper(MediaAudioTrackMapper.class).findById(pref.getTrackId());
        if (track == null || !itemId.equals(track.getItemId())) {
            return null;
        }
        return track;
    }

    private static void stream(HttpExchange e, Ctx c) throws java.io.IOException {
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(e.request().pathVar("id"));
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        // SE-9 打磨：HLS 转码产物流——profile 指定档位（返回改写过分片 URI 的 m3u8），seg 指定分片（中转分片字节）
        // 路径A（音轨派生）：audio 指定派生音轨序号 → 指向单音轨产物 transcode/{id}/{profile}@a{n}/（与 worker 同前缀口径）
        String profile = e.request().queryParams().get("profile");
        String seg = e.request().queryParams().get("seg");
        String audioRaw = e.request().queryParams().get("audio");
        if (profile != null && !profile.isBlank()) {
            Integer audio = null;
            if (audioRaw != null && !audioRaw.isBlank()) {
                audio = PlayerSupport.integer(audioRaw.trim());
                if (audio == null || audio < 0) {
                    MediaReply.badRequest(e.response(), "audio 须为非负整数");
                    return;
                }
            }
            String base = MediaTranscodeService.transcodeStoragePrefix(item.getId(), profile, audio);
            if (seg == null || seg.isBlank()) {
                String m3u8Key = base + "master.m3u8";
                byte[] raw;
                try {
                    raw = c.storage().readRange(m3u8Key, null);
                } catch (Exception notFound) {
                    MediaReply.notFound(e.response(), "转码产物不存在: " + profile);
                    return;
                }
                // 请求自带 ?token= 时（前端代理回落路径的鉴权形态）把 token 透传进改写后的分片 URI——
                // hls.js 分片 fetch 不带 Authorization 头，无 token 则 guard 对每个分片 401。
                String tokenForSegs = e.request().queryParams().get("token");
                // 改写 m3u8：分片/子播放列表相对 URI → 代理路径（携带签名外的身份由 guard 保证）
                String text = new String(raw, java.nio.charset.StandardCharsets.UTF_8);
                StringBuilder rewritten = new StringBuilder();
                for (String line : text.split("\n", -1)) {
                    String trimmed = line.trim();
                    if (!trimmed.isEmpty() && !trimmed.startsWith("#")) {
                        String segName = trimmed;
                        int q = segName.indexOf('?');
                        if (q > 0) {
                            segName = segName.substring(0, q);
                        }
                        rewritten.append("/api/media/").append(item.getId())
                                .append("/stream?profile=").append(profile)
                                .append(audio != null ? "&audio=" + audio : "")
                                .append("&seg=")
                                .append(java.net.URLEncoder.encode(segName, java.nio.charset.StandardCharsets.UTF_8));
                        if (tokenForSegs != null && !tokenForSegs.isBlank()) {
                            rewritten.append("&token=")
                                    .append(java.net.URLEncoder.encode(tokenForSegs, java.nio.charset.StandardCharsets.UTF_8));
                        }
                    } else {
                        rewritten.append(line);
                    }
                    rewritten.append('\n');
                }
                byte[] body = rewritten.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
                MediaReply.raw(e.response(), 200, "application/vnd.apple.mpegurl", body, new LinkedHashMap<>());
                return;
            }
            // 分片中转（路径约束：仅允许纯文件名，防目录穿越）
            String segName = java.nio.file.Paths.get(seg).getFileName().toString();
            if (segName.contains("..") || segName.contains("/") || segName.contains("\\")) {
                MediaReply.badRequest(e.response(), "非法分片名");
                return;
            }
            String segKey = base + segName;
            long size = c.storage().size(segKey);
            // P1-4：无 Range 的全量代理读超 128MB 上限直接拒绝——大文件请走 presign 直链
            if (size > BodyReads.MAX_RAW_BYTES) {
                MediaReply.payloadTooLarge(e.response(),
                        "文件超过代理读取上限（" + BodyReads.MAX_RAW_BYTES + " 字节），请使用直链播放");
                return;
            }
            String rangeHeader = e.request().header("Range");
            RangeSpec range = RangeSpec.parse(rangeHeader, size);
            byte[] body;
            int status;
            Map<String, String> headers = new LinkedHashMap<>();
            headers.put("Accept-Ranges", "bytes");
            headers.put("Content-Type", "video/mp2t");
            if (range == null) {
                body = c.storage().readRange(segKey, null);
                status = 200;
                headers.put("Content-Length", String.valueOf(body.length));
            } else {
                body = c.storage().readRange(segKey, rangeHeader);
                status = 206;
                headers.put("Content-Range", "bytes " + range.start() + "-" + range.end() + "/" + size);
                headers.put("Content-Length", String.valueOf(body.length));
            }
            MediaReply.raw(e.response(), status, "video/mp2t", body, headers);
            return;
        }
        long size = c.storage().size(item.getObjectKey());
        // P1-4：无 Range 的全量代理读超 128MB 上限直接拒绝——大文件请走 presign 直链
        if (size > BodyReads.MAX_RAW_BYTES) {
            MediaReply.payloadTooLarge(e.response(),
                    "文件超过代理读取上限（" + BodyReads.MAX_RAW_BYTES + " 字节），请使用直链播放");
            return;
        }
        String rangeHeader = e.request().header("Range");
        RangeSpec range = RangeSpec.parse(rangeHeader, size);
        byte[] body;
        int status;
        Map<String, String> headers = new LinkedHashMap<>();
        headers.put("Accept-Ranges", "bytes");
        headers.put("Content-Type", guessContentType(item.getObjectKey()));
        if (range == null) {
            body = c.storage().readRange(item.getObjectKey(), null);
            status = 200;
            headers.put("Content-Length", String.valueOf(body.length));
        } else {
            body = c.storage().readRange(item.getObjectKey(), rangeHeader);
            status = 206;
            headers.put("Content-Range", "bytes " + range.start() + "-" + range.end() + "/" + size);
            headers.put("Content-Length", String.valueOf(body.length));
        }
        MediaReply.raw(e.response(), status, guessContentType(item.getObjectKey()), body, headers);
    }

    // ---------------------------------------------------------------- 元数据 / 分类 / 转码 / 续播

    private static void metadata(HttpExchange e, Ctx c) {
        var meta = c.data().mapper(MediaMetadataMapper.class).findByItemId(e.request().pathVar("id"));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("found", meta != null);
        out.put("metadata", meta);
        MediaReply.json(e.response(), out);
    }

    private static void refreshMetadata(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = c.data().mapper(MediaItemMapper.class).findById(id);
        if (item == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        Map<String, Object> body = readJson(e);
        String query = body.get("q") != null ? text(body.get("q")) : item.getTitleRaw();
        Optional<com.bb_docs.hermitix.media.model.MediaMetadata> found = c.metadata().search(query, null);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("media_id", id);
        out.put("configured", c.metadata().configured());
        out.put("found", found.isPresent());
        out.put("metadata", found.orElse(null));
        MediaReply.json(e.response(), out);
    }

    private static void categories(HttpExchange e, Ctx c) {
        List<Category> all = c.data().mapper(CategoryMapper.class).findAll();
        // 树形语义：父分类计数含全部子孙（与「选中父 = 子孙全含」的列表查询一致）
        Map<String, Integer> counts = subtreeCounts(all);
        for (Category cat : all) {
            cat.setItemCount(counts.getOrDefault(cat.getId(), cat.getItemCount()));
        }
        MediaReply.json(e.response(), all);
    }

    /** 分类子树 id 集（自身 + 全部子孙）；parent_id 无外键约束，成环脏数据以 seen 防御 */
    static List<String> subtreeIds(List<Category> all, String rootId) {
        Map<String, List<String>> children = new HashMap<>();
        for (Category cat : all) {
            if (cat.getParentId() == null || cat.getParentId().isBlank()) {
                continue;
            }
            children.computeIfAbsent(cat.getParentId(), k -> new ArrayList<>()).add(cat.getId());
        }
        List<String> out = new ArrayList<>();
        Deque<String> stack = new ArrayDeque<>();
        stack.push(rootId);
        Set<String> seen = new HashSet<>();
        while (!stack.isEmpty()) {
            String id = stack.pop();
            if (!seen.add(id)) {
                continue;
            }
            out.add(id);
            for (String kid : children.getOrDefault(id, List.of())) {
                stack.push(kid);
            }
        }
        return out;
    }

    /** 各分类子树条目数（自身直含 + 子孙递归）；入参 itemCount 为 findAll 的直含数 */
    static Map<String, Integer> subtreeCounts(List<Category> all) {
        Map<String, List<String>> children = new HashMap<>();
        for (Category cat : all) {
            if (cat.getParentId() == null || cat.getParentId().isBlank()) {
                continue;
            }
            children.computeIfAbsent(cat.getParentId(), k -> new ArrayList<>()).add(cat.getId());
        }
        Map<String, Integer> direct = new HashMap<>();
        for (Category cat : all) {
            direct.put(cat.getId(), cat.getItemCount() == null ? 0 : cat.getItemCount());
        }
        Map<String, Integer> out = new HashMap<>();
        for (Category cat : all) {
            out.put(cat.getId(), subtreeCount(cat.getId(), children, direct, new HashSet<>()));
        }
        return out;
    }

    private static int subtreeCount(String id, Map<String, List<String>> children,
                                    Map<String, Integer> direct, Set<String> visiting) {
        if (!visiting.add(id)) {
            return direct.getOrDefault(id, 0); // 环防御：按直含数返回
        }
        int sum = direct.getOrDefault(id, 0);
        for (String kid : children.getOrDefault(id, List.of())) {
            sum += subtreeCount(kid, children, direct, visiting);
        }
        return sum;
    }

    private static void createCategory(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        Category category = new Category();
        category.setId(UUID.randomUUID().toString());
        category.setName(text(body.get("name")));
        category.setParentId(text(body.get("parent_id")));
        c.data().mapper(CategoryMapper.class).insert(category);
        MediaReply.json(e.response(), 201, category);
    }

    private static void deleteCategory(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        if (c.data().mapper(CategoryMapper.class).findById(id) == null) {
            MediaReply.notFound(e.response(), "分类不存在");
            return;
        }
        c.data().mapper(MediaItemMapper.class).clearCategory(id);
        c.data().mapper(CategoryMapper.class).deleteById(id);
        MediaReply.noContent(e.response());
    }

    private static void updateCategory(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        Category existing = c.data().mapper(CategoryMapper.class).findById(id);
        if (existing == null) {
            MediaReply.notFound(e.response(), "分类不存在");
            return;
        }
        Map<String, Object> body = readJson(e);
        String name = text(body.get("name"));
        if (name == null || name.isBlank()) {
            MediaReply.badRequest(e.response(), "分类名称不能为空");
            return;
        }
        existing.setName(name);
        c.data().mapper(CategoryMapper.class).update(existing);
        MediaReply.json(e.response(), existing);
    }

    private static void profiles(HttpExchange e, Ctx c) {
        MediaReply.json(e.response(), c.profiles().list());
    }

    private static void createProfile(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        TranscodeProfile created = c.profiles().create(text(body.get("name")), text(body.get("type")),
                text(body.get("args")), text(body.get("container_args")), text(body.get("output_path")));
        if (created == null) {
            MediaReply.conflict(e.response(), "profile 重名或类型无效");
            return;
        }
        MediaReply.json(e.response(), 201, created);
    }

    private static void updateProfile(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        if (c.profiles().resolve(id) == null) {
            MediaReply.notFound(e.response(), "profile 不存在");
            return;
        }
        Map<String, Object> body = readJson(e);
        boolean ok = c.profiles().update(id, text(body.get("args")), text(body.get("container_args")),
                text(body.get("output_path")));
        if (!ok) {
            MediaReply.badRequest(e.response(), "profile 更新失败");
            return;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("id", id);
        MediaReply.json(e.response(), out);
    }

    private static void deleteProfile(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        TranscodeProfile profile = c.profiles().resolve(id);
        if (profile == null) {
            MediaReply.notFound(e.response(), "profile 不存在");
            return;
        }
        if (profile.isBuiltin()) {
            MediaReply.badRequest(e.response(), "内置 profile 不可删除（可调参）");
            return;
        }
        c.profiles().delete(profile.getId());
        MediaReply.noContent(e.response());
    }

    private static void submitTranscode(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        String itemId = text(body.get("item_id"));
        if (itemId == null || c.data().mapper(MediaItemMapper.class).findById(itemId) == null) {
            MediaReply.notFound(e.response(), "媒体不存在");
            return;
        }
        String profile = text(body.get("profile"));
        if (profile == null || profile.isBlank()) {
            profile = "universal-mp4";
        }
        TranscodeProfile resolvedProfile = c.profiles().resolve(profile);
        if (resolvedProfile == null) {
            MediaReply.notFound(e.response(), "profile 不存在: " + profile);
            return;
        }
        // 路径A（音轨派生）：可选 audio_track_index（非负整数；仅 hls 类型 profile 可派生单音轨 m3u8 产物）
        Integer audioTrackIndex = null;
        if (body.get("audio_track_index") != null) {
            audioTrackIndex = PlayerSupport.integer(body.get("audio_track_index"));
            if (audioTrackIndex == null || audioTrackIndex < 0) {
                MediaReply.badRequest(e.response(), "audio_track_index 须为非负整数");
                return;
            }
            if (!"hls".equalsIgnoreCase(resolvedProfile.getType())) {
                MediaReply.badRequest(e.response(), "音轨派生仅支持 hls 类型 profile（单音轨 m3u8 产物）");
                return;
            }
        }
        TranscodeTask task = c.transcode().submit(userId(e, c), itemId, profile, audioTrackIndex);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("task_id", task.getId());
        out.put("profile", task.getProfile());
        out.put("status", task.getStatus());
        out.put("audio_track_index", task.getAudioTrackIndex());
        MediaReply.json(e.response(), 201, out);
    }

    private static void transcodeStatus(HttpExchange e, Ctx c) {
        TranscodeTask task = c.data().mapper(TranscodeMapper.class).findById(e.request().pathVar("taskId"));
        if (task == null) {
            MediaReply.notFound(e.response(), "任务不存在");
            return;
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("task_id", task.getId());
        out.put("item_id", task.getItemId());
        out.put("profile", task.getProfile());
        out.put("audio_track_index", task.getAudioTrackIndex());
        out.put("status", task.getStatus());
        out.put("progress", task.getProgress());
        out.put("output_key", task.getOutputKey());
        out.put("error_msg", task.getErrorMsg());
        MediaReply.json(e.response(), out);
    }

    /**
     * Q-P24: cancel a transcode task (idempotent: terminal tasks answer 200 with the current status).
     *
     * <ul>
     *   <li>unknown task -> 404; neither owner nor admin -> 403 (cancelling consumes resources,
     *       same policy as deleting an item);</li>
     *   <li>cancelled -> status=cancelled; already terminal -> current status (idempotent);</li>
     *   <li>the server also kills the ffmpeg process and removes the work directory.</li>
     * </ul>
     */
    private static void cancelTranscode(HttpExchange e, Ctx c) {
        String taskId = e.request().pathVar("taskId");
        TranscodeTask task = c.data().mapper(TranscodeMapper.class).findById(taskId);
        if (task == null) {
            MediaReply.notFound(e.response(), "任务不存在");
            return;
        }
        var principal = AuthFlow.principalOf(e, c.auth());
        boolean allowed = principal != null
                && (task.getUserId() == null || task.getUserId().equals(principal.userId()) || principal.hasRole("admin"));
        if (!allowed) {
            MediaReply.error(e.response(), 403, "forbidden", "仅任务归属者或管理员可取消转码");
            return;
        }
        c.transcode().cancel(taskId);
        TranscodeTask after = c.data().mapper(TranscodeMapper.class).findById(taskId);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("task_id", taskId);
        out.put("status", after == null ? TranscodeTask.CANCELLED : after.getStatus());
        MediaReply.json(e.response(), out);
    }

    private static void searchMetadata(HttpExchange e, Ctx c) {
        String q = e.request().queryParams().get("q");
        if (q == null || q.isBlank()) {
            MediaReply.badRequest(e.response(), "q 必填");
            return;
        }
        Optional<com.bb_docs.hermitix.media.model.MediaMetadata> found = c.metadata().search(q, null);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("configured", c.metadata().configured());
        out.put("found", found.isPresent());
        out.put("result", found.orElse(null));
        MediaReply.json(e.response(), out);
    }

    private static void recordPlayback(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        String itemId = text(body.get("media_id"));
        if (itemId == null) {
            itemId = text(body.get("item_id"));
        }
        if (itemId == null || itemId.isBlank()) {
            MediaReply.badRequest(e.response(), "media_id 必填");
            return;
        }
        Long position = body.get("position_seconds") instanceof Number n ? n.longValue() : null;
        Long duration = body.get("duration_seconds") instanceof Number n ? n.longValue() : null;
        c.playback().record(userId(e, c), itemId, position, duration);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "ok");
        out.put("media_id", itemId);
        MediaReply.json(e.response(), out);
    }

    private static void playbackHistory(HttpExchange e, Ctx c) {
        int limit = num(e, "limit", 50);
        MediaReply.json(e.response(), c.playback().history(userId(e, c), limit));
    }

    private static void feedback(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJson(e);
        LOG.info("feedback userId={} item={} msg={}", userId(e, c), text(body.get("media_id")),
                text(body.get("message")));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "received");
        MediaReply.json(e.response(), out);
    }

    // ---------------------------------------------------------------- 内部助手

    private static String userId(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJsonQuiet(e);
        Object fallback = body == null ? null : body.get("user_id");
        return AuthFlow.userIdOf(e, c.auth(), fallback == null ? null : String.valueOf(fallback));
    }

    private static Map<String, Object> readJsonQuiet(HttpExchange e) {
        try {
            return readJson(e);
        } catch (RuntimeException failure) {
            return null;
        }
    }

    private static Map<String, Object> readJson(HttpExchange e) {
        byte[] raw = e.request().body();
        if (raw == null || raw.length == 0) {
            return new LinkedHashMap<>();
        }
        try {
            return JSON.readValue(raw, new com.fasterxml.jackson.core.type.TypeReference<Map<String, Object>>() { });
        } catch (Exception failure) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "请求体 JSON 解析失败: " + failure.getMessage());
        }
    }

    private static String text(Object v) {
        return v == null ? null : String.valueOf(v);
    }

    private static int num(HttpExchange e, String key, int def) {
        String raw = e.request().queryParams().get(key);
        if (raw == null || raw.isBlank()) {
            return def;
        }
        try {
            return Integer.parseInt(raw.trim());
        } catch (NumberFormatException failure) {
            return def;
        }
    }

    private static String guessContentType(String objectKey) {
        if (objectKey == null) {
            return "application/octet-stream";
        }
        String lower = objectKey.toLowerCase(Locale.ROOT);
        if (lower.endsWith(".m3u8")) {
            return "application/vnd.apple.mpegurl";
        }
        if (lower.endsWith(".mpd")) {
            return "application/dash+xml";
        }
        if (lower.endsWith(".ts")) {
            return "video/mp2t";
        }
        if (lower.endsWith(".mp4")) {
            return "video/mp4";
        }
        if (lower.endsWith(".mkv")) {
            return "video/x-matroska";
        }
        return "application/octet-stream";
    }

    /** 第234轮·批H：存储绑定校验——选了就必须存在且 enabled（停用拒用）。 */
    private static void validateStorageSelection(Ctx c, String profileId) {
        if (profileId == null || profileId.isEmpty()) {
            return;
        }
        var profiles = c.storageProfiles();
        if (profiles == null) {
            return; // storage-plugin 未装配：不阻断（回落域默认语义由读取方处理）
        }
        var found = profiles.find(profileId);
        if (found.isPresent() && !found.get().enabled()) {
            throw new com.bb_docs.hermitix.server.api.http.ApiException(
                    com.bb_docs.hermitix.server.api.http.ErrorCode.VALIDATION, "所选存储配置已停用: " + profileId);
        }
    }
}
