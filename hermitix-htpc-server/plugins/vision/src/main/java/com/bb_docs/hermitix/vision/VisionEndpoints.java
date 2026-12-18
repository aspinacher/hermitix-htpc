package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.AnnotationMapper;
import com.bb_docs.hermitix.vision.mapper.CategoryMapper;
import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.TagMapper;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Annotation;
import com.bb_docs.hermitix.vision.model.Category;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.GalleryMember;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.model.Tag;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionConvertService;
import com.bb_docs.hermitix.vision.service.VisionUploadService;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionObjectIO;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import com.bb_docs.hermitix.vision.service.VisionSyncService;
import com.bb_docs.hermitix.vision.service.VisionStorage;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import com.bb_docs.hermitix.server.api.http.Names;

/** vision 端点装配（M2，docs/05 VI-1~3）：宿主统一信封（json() 只写 data）。 */
final class VisionEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    record Ctx(DataAccess data, VisionConfig cfg, VisionStorage storage,
               VisionScanService scan, VisionConvertService convert, VisionUploadService upload,
               AuthService auth, com.bb_docs.hermitix.server.api.event.EventBus events,
               com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles) {

        /** 发布审计事件（events 可为 null——测试/无事件插件场景）。 */
        void publish(com.bb_docs.hermitix.server.api.event.ServerEvent event) {
            if (events != null) {
                events.publish(event);
            }
        }
    }

    private VisionEndpoints() {
    }

    static void register(Router router, Ctx c) {
        Middleware guard = VisionGuard.guard(c.auth());

        router.post("/api/vision/scan", guard, e -> scan(e, c));
        router.get("/api/vision/dates", guard, e -> dates(e, c));
        router.get("/api/vision/photos", guard, e -> timeline(e, c));
        router.get("/api/vision/photo/{id}/thumb", guard, e -> thumb(e, c));
        router.get("/api/vision/photo/{id}/original", guard, e -> originalPhoto(e, c));
        router.get("/api/vision/albums", guard, e -> albums(e, c));
        router.post("/api/vision/albums", guard, e -> createAlbum(e, c));
        router.put("/api/vision/albums/{id}", guard, e -> renameAlbum(e, c));
        router.delete("/api/vision/albums/{id}", guard, e -> deleteAlbum(e, c));
        router.get("/api/vision/albums/{id}/photos", guard, e -> albumPhotos(e, c));
        router.post("/api/vision/albums/{id}/photos", guard, e -> addAlbumPhoto(e, c));
        router.delete("/api/vision/albums/{id}/photos/{photoId}", guard, e -> removeAlbumPhoto(e, c));
        // 第238轮·§3 空间密码（相册首发）：设/改/取消/查询/解锁
        router.put("/api/vision/albums/{id}/password", guard, e -> setAlbumPassword(e, c));
        router.delete("/api/vision/albums/{id}/password", guard, e -> clearAlbumPassword(e, c));
        router.get("/api/vision/albums/{id}/password", guard, e -> albumPasswordState(e, c));
        router.post("/api/vision/albums/{id}/unlock", guard, e -> unlockAlbum(e, c));

        // 分类（VI-5，hermitix-vision/docs/02）
        router.get("/api/vision/categories", guard, e -> categories(e, c));
    // V7 多级树：平面全量（含 parent_id）由前端 buildTree 渲染；服务端只保数据契约。
    router.get("/api/vision/categories/tree", guard, e -> categoryTree(e, c));
        // 第249轮·用户口径「相册是一级目录，分类是相册内的二三级目录」：分类归属相册
        router.get("/api/vision/albums/{id}/categories", guard, e -> albumCategories(e, c));
        router.post("/api/vision/albums/{id}/categories", guard, e -> createAlbumCategory(e, c));
        router.post("/api/vision/categories", guard, e -> createCategory(e, c));
        router.put("/api/vision/categories/{id}", guard, e -> updateCategory(e, c));
        router.delete("/api/vision/categories/{id}", guard, e -> deleteCategory(e, c));
        router.post("/api/vision/categories/{id}/photos", guard, e -> markCategoryPhotos(e, c));
        router.delete("/api/vision/categories/{id}/photos/{photoId}", guard, e -> unmarkCategoryPhoto(e, c));

        // 详情聚合 + 批注（VI-6/VI-7）
        router.get("/api/vision/photo/{id}", guard, e -> photoDetail(e, c));
        router.post("/api/vision/photo/{id}/annotations", guard, e -> createAnnotation(e, c));
        // 自审：导出链路调用 GET /annotations（客户端 list_annotations）——此前仅有 POST，导出全失败（405）
        router.get("/api/vision/photo/{id}/annotations", guard, e -> listAnnotations(e, c));
        router.post("/api/vision/photo/{id}/convert", guard, e -> convertPhoto(e, c));
        router.post("/api/vision/upload", guard, e -> uploadPhoto(e, c));
        router.post("/api/vision/photo/{photoId}/thumb-source", guard, e -> thumbSource(e, c));
        router.delete("/api/vision/photo/{photoId}", guard, e -> deletePhoto(e, c));
        router.put("/api/vision/annotation/{id}", guard, e -> updateAnnotation(e, c));
        // ---------- 标签（v2，一图多标签） ----------
        router.get("/api/vision/gallery/{id}/tags", guard, e -> galleryTags(e, c));
        router.post("/api/vision/gallery/{id}/tags", guard, e -> createGalleryTag(e, c));
        router.delete("/api/vision/tag/{tagId}", guard, e -> deleteTag(e, c));
        router.get("/api/vision/photo/{photoId}/tags", guard, e -> photoTags(e, c));
        router.post("/api/vision/photo/{photoId}/tags", guard, e -> setPhotoTags(e, c));
        router.delete("/api/vision/photo/{photoId}/tag/{tagId}", guard, e -> removePhotoTag(e, c));

        // ---------- 分类物理联动（v2.1） ----------
        router.get("/api/vision/gallery/{id}/categories", guard, e -> galleryCategories(e, c));
        router.post("/api/vision/gallery/{id}/categories", guard, e -> createGalleryCategory(e, c));
        router.put("/api/vision/category/{id}", guard, e -> renameCategory(e, c));
        router.delete("/api/vision/category/{id}", guard, e -> deleteCategoryPhysical(e, c));
        router.post("/api/vision/photo/{photoId}/move", guard, e -> movePhoto(e, c));

        // ---------- 图库（v2 权限容器） ----------
        router.get("/api/vision/galleries", guard, e -> galleries(e, c));
        router.post("/api/vision/galleries", guard, e -> createGallery(e, c));
        router.put("/api/vision/gallery/{id}", guard, e -> updateGallery(e, c));
        router.delete("/api/vision/gallery/{id}", guard, e -> deleteGallery(e, c));
        router.get("/api/vision/gallery/{id}/members", guard, e -> galleryMembers(e, c));
        router.post("/api/vision/gallery/{id}/members", guard, e -> addGalleryMember(e, c));
        router.delete("/api/vision/gallery/{id}/members/{userId}", guard, e -> removeGalleryMember(e, c));
        router.delete("/api/vision/annotation/{id}", guard, e -> deleteAnnotation(e, c));

        // ---------- 回收站（VIS-35，M3）：新逻辑全部在 VisionTrashEndpoints/VisionTrashService ----------
        VisionTrashEndpoints.register(router, c);
    }

    // ---------- 扫描（VI-1） ----------

    private static void scan(HttpExchange e, Ctx c) {
        String galleryId = textBody(e).pathOptional("galleryId").orElse(null);
        String userId = VisionGuard.userIdOf(e, c.auth());
        // B 修（缺陷清单案例 B）：显式 galleryId 校验成员；缺省走默认图库回退（原读错字段+无回退致新装用户必 403）
        galleryId = VisionGuard.resolveGalleryId(c.data(), galleryId, userId, c.cfg().visionPrefix());
        requireRole(c.data().mapper(GalleryMapper.class), galleryId, userId, "owner", "editor");
        e.response().json(200, c.scan().scan(galleryId, userId));
    }

    // ---------- 时间线（VI-2） ----------

    private static void dates(HttpExchange e, Ctx c) {
        Filters f = Filters.of(e);
        String userId = VisionGuard.userIdOf(e, c.auth());
        String galleryId = VisionGuard.resolveGalleryId(c.data(), e.request().queryParams().get("galleryId"), userId, c.cfg().visionPrefix());
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        List<String> dates = f.any()
                ? pm.datesFiltered(galleryId, f.categoryId(), f.uncategorized(), f.from(), f.to(), f.format(), f.q(), f.tagId(), f.albumId())
                : pm.dates(galleryId);
        e.response().json(200, dates);
    }

    private static void timeline(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 60), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        // 自审：畸形日期此前直接进 SQL → 500（应 400）——统一格式校验 yyyy-MM-dd
        String date = requireDate(q.get("date"));
        Filters f = Filters.of(e);
        String userId = VisionGuard.userIdOf(e, c.auth());
        String galleryId = VisionGuard.resolveGalleryId(c.data(), q.get("galleryId"), userId, c.cfg().visionPrefix());
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        List<Photo> items = f.any()
                ? pm.timelineFiltered(galleryId, date, f.categoryId(), f.uncategorized(), f.from(), f.to(), f.format(), f.q(), f.tagId(), f.albumId(), limit, offset)
                : pm.timeline(galleryId, date, limit, offset);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("date", date);
        out.put("limit", limit);
        out.put("offset", offset);
        if (f.any()) {
            out.put("filter", f);
        }
        e.response().json(200, out);
    }


    // ---------- 图库（v2 权限容器） ----------


    // ---------- 分类物理联动（v2.1，docs/04 第 4 节） ----------

    private static void galleryCategories(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "gallery id");
        requireRole(c.data().mapper(GalleryMapper.class), id, userId, "owner", "editor", "viewer");
        e.response().json(200, c.data().mapper(CategoryMapper.class).listByGallery(id));
    }

    private static void createGalleryCategory(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String gid = e.request().pathVar("id");
        requireNonBlank(gid, "gallery id");
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, gid, userId, "owner", "editor");
        Gallery g = gm.findById(gid);
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        if (name.contains("/") || name.contains("\\")) {
            throw new ApiException(ErrorCode.VALIDATION, "分类名不能含路径分隔符");
        }
        CategoryMapper cm = c.data().mapper(CategoryMapper.class);
        requireSafeTagName(name); // csv 同款防护（categories_csv 以 ;; 聚合）
        if (cm.findByName(gid, name) != null) {
            throw new ApiException(ErrorCode.CONFLICT, "同名分类已存在: " + name);
        }
        Category cat = new Category();
        cat.setId(UUID.randomUUID().toString());
        cat.setGalleryId(gid);
        cat.setUserId(userId);
        cat.setName(name);
                // V7 多级树：parent_id 可选——传了必须存在且同图库（禁跨库挂靠）；空=根分类。
        String parentId = b.pathOptional("parentId").orElse(null);
        if (parentId != null && !parentId.isEmpty()) {
            com.bb_docs.hermitix.vision.model.Category parent = c.data().mapper(CategoryMapper.class).findById(parentId);
            if (parent == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "父分类不存在: " + parentId);
            }
            if (parent.getGalleryId() != null && !parent.getGalleryId().equals(cat.getGalleryId())) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "父分类须属于同一图库");
            }
        }
        cat.setParentId(parentId);
        cat.setCreatedAt(LocalDateTime.now());
        cm.insert(cat);
        if (!c.storage().isDegraded()) {
            try {
                c.storage().ensureDir(g.getPrefix() + name + "/");
            } catch (Exception dirFailure) {
                // 目录创建失败不阻断（首张照片/扫描时重试）
            }
        }
        e.response().json(200, cat);
    }

    private static void renameCategory(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String cid = e.request().pathVar("id");
        requireNonBlank(cid, "category id");
        CategoryMapper cm = c.data().mapper(CategoryMapper.class);
        Category cat = cm.findById(cid);
        if (cat == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在: " + cid);
        }
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, cat.getGalleryId(), userId, "owner", "editor");
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        if (name.contains("/") || name.contains("\\")) {
            throw new ApiException(ErrorCode.VALIDATION, "分类名不能含路径分隔符");
        }
        requireSafeTagName(name); // csv 同款防护
        if (name.equals(cat.getName())) {
            e.response().json(200, cat);
            return;
        }
        if (cm.findByName(cat.getGalleryId(), name) != null) {
            throw new ApiException(ErrorCode.CONFLICT, "同名分类已存在: " + name);
        }
        Gallery g = gm.findById(cat.getGalleryId());
        String oldPrefix = g.getPrefix() + cat.getName() + "/";
        String newPrefix = g.getPrefix() + name + "/";
        List<Photo> rows = c.data().mapper(PhotoMapper.class).findByPrefix(cat.getGalleryId(), oldPrefix);
        // 第294轮：迁移按行内 profile 路由；仅当存在未绑定行时才受全局降级阻断（绑定行不受影响）
        boolean needsGlobalStorage = rows.stream()
                .anyMatch(row -> row.getStorageProfileId() == null || row.getStorageProfileId().isBlank());
        if (needsGlobalStorage && c.storage().isDegraded()) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法同步目录");
        }
        VisionSyncService.moveCategoryPhotos(rows, oldPrefix, newPrefix,
                row -> (from, to) -> c.storage().ioFor(row.getStorageProfileId()).move(from, to),
                c.data().mapper(PhotoMapper.class));
        cm.update(cid, name, null, null, null);
        try {
            c.storage().deleteObject(oldPrefix + ".keep");
        } catch (Exception ignored) {
            // 无哨兵则跳过
        }
        try {
            c.storage().ensureDir(newPrefix);
        } catch (Exception ignored) {
            // 新目录哨兵（已有对象时可不建，失败不阻断）
        }
        e.response().json(200, cm.findById(cid));
    }

    private static void deleteCategoryPhysical(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String cid = e.request().pathVar("id");
        requireNonBlank(cid, "category id");
        CategoryMapper cm = c.data().mapper(CategoryMapper.class);
        Category cat = cm.findById(cid);
        if (cat == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在: " + cid);
        }
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, cat.getGalleryId(), userId, "owner", "editor");
        Gallery g = gm.findById(cat.getGalleryId());
        String dirPrefix = g.getPrefix() + cat.getName() + "/";
        long remaining = c.data().mapper(PhotoMapper.class).countByPrefix(cat.getGalleryId(), dirPrefix);
        if (remaining > 0) {
            throw new ApiException(ErrorCode.VALIDATION, "目录非空（" + remaining + " 张），请先移走照片");
        }
        cm.delete(cid);
        if (!c.storage().isDegraded()) {
            try {
                c.storage().deleteObject(dirPrefix + ".keep");
            } catch (Exception ignored) {
                // 无哨兵则跳过
            }
        }
        e.response().json(200, Map.of("deleted", cid));
    }

    private static void movePhoto(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String pid = e.request().pathVar("photoId");
        requireNonBlank(pid, "photo id");
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        Photo p = pm.findById(pid);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + pid);
        }
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, p.getGalleryId(), userId, "owner", "editor");
        Body b = textBody(e);
        String categoryId = b.pathOptional("categoryId").orElse(null);
        String categoryName = b.pathOptional("categoryName").orElse(null);
        CategoryMapper cm = c.data().mapper(CategoryMapper.class);
        Category target = null;
        if (categoryId != null && !categoryId.isBlank()) {
            target = cm.findById(categoryId);
            // 第260轮·实测 bug：原校验是 gallery_id 相等，但 V10 起分类建在**相册**下
            // （album_id 有值、gallery_id 为空）→ 永远不匹配，批量移动整条链路 404 不可用。
            // 改为按**用户归属**校验（安全属性不变：不能移进他人分类），
            // 仅当两者都带 gallery_id 时才额外要求同图库（兼容旧图库模型数据）。
            boolean sameOwner = target != null && userId.equals(target.getUserId());
            boolean galleryOk = target != null
                    && (target.getGalleryId() == null || p.getGalleryId() == null
                        || p.getGalleryId().equals(target.getGalleryId()));
            if (target == null || !sameOwner || !galleryOk) {
                throw new ApiException(ErrorCode.NOT_FOUND, "目标分类不存在或无权访问");
            }
        } else if (categoryName != null && !categoryName.isBlank()) {
            // 原来按 gallery 查名（相册分类 gallery_id 为空 → 查不到）；改为按用户全查后匹配，
            // 保持「同名取第一个」的历史语义。
            java.util.List<com.bb_docs.hermitix.vision.model.Category> mine = cm.listByUser(userId);
            for (com.bb_docs.hermitix.vision.model.Category cc : mine) {
                if (categoryName.trim().equals(cc.getName())) { target = cc; break; }
            }
            if (target == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "目标分类不存在: " + categoryName);
            }
        }
        // 两参皆空 = 移回图库根（未分类；v2.1 物理联动语义）
        Gallery g = gm.findById(p.getGalleryId());
        String targetPrefix = (target != null) ? g.getPrefix() + target.getName() + "/" : g.getPrefix();
        String filename = p.getObjectKey().substring(p.getObjectKey().lastIndexOf('/') + 1);
        String newKey = targetPrefix + filename;
        // 第294轮：按行内 profile 路由迁移（源/目标同存储——存储内 move 语义）
        VisionObjectIO io = c.storage().ioFor(p.getStorageProfileId());
        if (io.isDegraded()) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法移动");
        }
        VisionSyncService.movePhoto(p, newKey, io::move, pm);
        // 自审：逻辑联动——此前仅搬物理键（分类链接表未动，立即筛选不命中，须等扫描同步）；
        // 移动=物理+逻辑一致：目标分类则替换链接，移回根部则清除链接
        pm.deletePhotoLinksByPhoto(pid);
        if (target != null) {
            cm.insertPhotoLink(java.util.UUID.randomUUID().toString(), target.getId(), pid);
        }
        e.response().json(200, pm.findById(pid));
    }


    // ---------- 标签（v2，一图多标签，docs/04） ----------

    private static void galleryTags(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String gid = e.request().pathVar("id");
        requireNonBlank(gid, "gallery id");
        requireRole(c.data().mapper(GalleryMapper.class), gid, userId, "owner", "editor", "viewer");
        e.response().json(200, c.data().mapper(TagMapper.class).listByGallery(gid));
    }

    private static void createGalleryTag(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String gid = e.request().pathVar("id");
        requireNonBlank(gid, "gallery id");
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, gid, userId, "owner", "editor");
        String name = textBody(e).pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        requireSafeTagName(name);
        requireNameLen(name, "标签名", 64);
        TagMapper tm = c.data().mapper(TagMapper.class);
        Tag existing = tm.findByName(gid, name);
        if (existing != null) {
            e.response().json(200, existing);
            return;
        }
        Tag t = new Tag();
        t.setId(UUID.randomUUID().toString());
        t.setGalleryId(gid);
        t.setName(name);
        t.setCreatedAt(LocalDateTime.now());
        tm.insert(t);
        e.response().json(200, t);
    }

    /** 标签名安全校验：禁 ;; 与 |（tags_csv 以 ;; 分隔聚合，含分隔符会破坏解析）。 */
    private static void requireSafeTagName(String name) {
        if (name.contains(";;") || name.contains("|")) {
            throw new ApiException(ErrorCode.VALIDATION, "标签名不能含 ;; 或 |");
        }
    }

    /** 图库名校验：禁路径分隔符与 ..（prefix=visionPrefix+name+"/"，防路径穿越）。 */
    private static void requireSafeGalleryName(String name) {
        if (name.contains("/") || name.contains("\\") || name.contains("..")) {
            throw new ApiException(ErrorCode.VALIDATION, "图库名不能含路径分隔符或 ..");
        }
    }

    private static void deleteTag(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String tagId = e.request().pathVar("tagId");
        requireNonBlank(tagId, "tag id");
        TagMapper tm = c.data().mapper(TagMapper.class);
        Tag t = tm.findById(tagId);
        if (t == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在: " + tagId);
        }
        requireRole(c.data().mapper(GalleryMapper.class), t.getGalleryId(), userId, "owner", "editor");
        tm.deletePhotoLinks(tagId);
        tm.delete(tagId);
        c.publish(new com.bb_docs.hermitix.server.api.event.ServerEvent.TagDeleted(tagId, userId, java.time.Instant.now()));
        e.response().json(200, Map.of("deleted", tagId));
    }



    private static void photoTags(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String pid = e.request().pathVar("photoId");
        requireNonBlank(pid, "photo id");
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        Photo p = pm.findById(pid);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + pid);
        }
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor", "viewer");
        e.response().json(200, c.data().mapper(TagMapper.class).listByPhoto(pid));
    }

    /** 一图多标签打标：names 数组按名 upsert（同名幂等）后逐一关联；返回照片全部标签 */
    private static void setPhotoTags(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String pid = e.request().pathVar("photoId");
        requireNonBlank(pid, "photo id");
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        Photo p = pm.findById(pid);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + pid);
        }
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor");
        List<String> names = textBody(e).stringList("names");
        if (names.isEmpty()) {
            throw new ApiException(ErrorCode.VALIDATION, "names 必填（字符串数组）");
        }
        TagMapper tm = c.data().mapper(TagMapper.class);
        for (String name : names) {
            requireSafeTagName(name);
            Tag t = tm.findByName(p.getGalleryId(), name);
            if (t == null) {
                t = new Tag();
                t.setId(UUID.randomUUID().toString());
                t.setGalleryId(p.getGalleryId());
                t.setName(name);
                t.setCreatedAt(LocalDateTime.now());
                tm.insert(t);
            }
            tm.link(pid, t.getId());
        }
        e.response().json(200, tm.listByPhoto(pid));
    }

    private static void removePhotoTag(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String pid = e.request().pathVar("photoId");
        String tagId = e.request().pathVar("tagId");
        requireNonBlank(pid, "photo id");
        requireNonBlank(tagId, "tag id");
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        Photo p = pm.findById(pid);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + pid);
        }
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor");
        c.data().mapper(TagMapper.class).unlink(pid, tagId);
        e.response().json(200, c.data().mapper(TagMapper.class).listByPhoto(pid));
    }

    private static void galleries(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(GalleryMapper.class).listByUser(userId));
    }

    private static void createGallery(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String name = textBody(e).pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        requireSafeGalleryName(name);
        requireNameLen(name, "图库名", 255);
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        if (gm.countByName(userId, name) > 0) {
            throw new ApiException(ErrorCode.CONFLICT, "同名图库已存在: " + name);
        }
        Gallery g = new Gallery();
        g.setId(UUID.randomUUID().toString());
        g.setOwnerId(userId);
        g.setName(name);
        g.setPrefix(c.cfg().visionPrefix() + name + "/");
        g.setCreatedAt(LocalDateTime.now());
        gm.insert(g);
        gm.insertMember(g.getId(), userId, "owner");
        // 物理联动：建父文件夹（.keep 哨兵）
        if (!c.storage().isDegraded()) {
            try {
                c.storage().ensureDir(g.getPrefix());
            } catch (Exception dirFailure) {
                // 目录创建失败不阻断建库（首张照片/扫描时重试）
            }
        }
        g.setMyRole("owner");
        e.response().json(200, g);
    }

    private static void updateGallery(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "gallery id");
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, id, userId, "owner");
        String name = textBody(e).pathOptional("name").orElse(null);
        if (name == null || name.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "name 必填（v2 物理联动：图库名=父文件夹名）");
        }
        requireSafeGalleryName(name);
        requireNameLen(name, "图库名", 255); // 物理联动防护（同创建）
        gm.update(id, name, null);
        e.response().json(200, gm.findById(id));
    }

    private static void deleteGallery(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "gallery id");
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, id, userId, "owner");
        // 用户指令（2026-11-22）：删库默认保留磁盘文件；deleteFiles=true 才物理清理前缀
        boolean deleteFiles = Boolean.parseBoolean(e.request().queryParams().getOrDefault("deleteFiles", "false"));
        Gallery g = gm.findById(id);
        // 自审：删库前快照照片键（上传对象在 photos/upload/ 前缀之外——仅删前缀会留孤儿）
        java.util.List<Photo> doomed = c.data().mapper(PhotoMapper.class).findByGallery(id);
        gm.deleteAnnotationsByGallery(id);
        gm.deletePhotoLinksByGallery(id);
        gm.deleteAlbumPhotosByGallery(id);
        gm.deletePhotoTagLinksByGallery(id);
        gm.deleteTagsByGallery(id);
        gm.deletePhotosByGallery(id);
        gm.deleteCategoriesByGallery(id);
        gm.deleteMembers(id);
        gm.delete(id);
        c.publish(new com.bb_docs.hermitix.server.api.event.ServerEvent.GalleryDeleted(id, userId, java.time.Instant.now()));
        if (deleteFiles && g != null) {
            // 第294轮：对象删除按行内 profile 路由；前缀清扫仍在全局存储（绑定前缀随对象写入物化，无清扫缝）
            boolean globalOk = !c.storage().isDegraded();
            try {
                // 逐个删对象（覆盖 photos/upload/ 等前缀之外的键）+ 缩略图
                for (Photo dp : doomed) {
                    try {
                        if (!globalOk && (dp.getStorageProfileId() == null || dp.getStorageProfileId().isBlank())) {
                            continue; // 全局降级且行未绑定：跳过（可后续重试，不孤儿化）
                        }
                        VisionObjectIO io = c.storage().ioFor(dp.getStorageProfileId());
                        io.deleteObject(dp.getObjectKey());
                        if (dp.getThumbKey() != null && !dp.getThumbKey().isBlank()) {
                            io.deleteObject(dp.getThumbKey());
                        }
                    } catch (Exception oneFailure) {
                        // 单个对象失败不阻断（继续删其余）
                    }
                }
                if (globalOk) {
                    c.storage().deletePrefix(g.getPrefix());
                }
            } catch (Exception cleanupFailure) {
                // 物理清理失败不阻断（文件可后续重试清理）
            }
        }
        e.response().json(200, Map.of("deleted", id, "filesDeleted", deleteFiles));
    }

    private static void galleryMembers(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "gallery id");
        requireRole(c.data().mapper(GalleryMapper.class), id, userId, "owner", "editor", "viewer");
        e.response().json(200, c.data().mapper(GalleryMapper.class).listMembers(id));
    }

    private static void addGalleryMember(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "gallery id");
        Body b = textBody(e);
        String member = b.pathOptional("userId").orElse(null);
        String role = b.pathOptional("role").orElse("viewer");
        requireNonBlank(member, "userId");
        if (!"owner".equals(role) && !"editor".equals(role) && !"viewer".equals(role)) {
            throw new ApiException(ErrorCode.VALIDATION, "role 仅支持 owner/editor/viewer");
        }
        requireRole(c.data().mapper(GalleryMapper.class), id, userId, "owner");
        // 自审：幂等添加（重复 add 曾撞 PK 500——已存在则改角色）
        GalleryMapper gm2 = c.data().mapper(GalleryMapper.class);
        if (gm2.roleOf(id, member) != null) {
            gm2.updateMemberRole(id, member, role);
        } else {
            gm2.insertMember(id, member, role);
        }
        e.response().json(200, Map.of("galleryId", id, "userId", member, "role", role));
    }

    private static void removeGalleryMember(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        String member = e.request().pathVar("userId");
        requireNonBlank(id, "gallery id");
        requireNonBlank(member, "userId");
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, id, userId, "owner");
        if (member.equals(userId)) {
            throw new ApiException(ErrorCode.VALIDATION, "不能移除自己（owner）");
        }
        gm.deleteMember(id, member);
        e.response().json(200, Map.of("removed", member));
    }

    /** 图库角色校验：非成员 403；不在允许名单 403 */
    private static String requireRole(GalleryMapper gm, String galleryId, String userId, String... allowed) {
        String role = gm.roleOf(galleryId, userId);
        if (role == null) {
            throw new ApiException(ErrorCode.FORBIDDEN, "无权访问该图库");
        }
        if (!java.util.Arrays.asList(allowed).contains(role)) {
            throw new ApiException(ErrorCode.FORBIDDEN, "权限不足（" + role + "）");
        }
        return role;
    }

        /** VC-19：相册重命名（owner/editor；名字必填去空白）。第292轮（album-hub-fe 缺口）：
     *  同端点接受 storageProfileId/storagePrefix——PUT 全量替换语义：缺失/null=清除绑定（回落域默认）；
     *  非空 profileId 校验存在性（400）+ enabled（422，与 createAlbum 同款口径）；prefix 穿越禁同 createAlbum。 */
    private static void renameAlbum(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        com.bb_docs.hermitix.vision.model.Album album = c.data().mapper(AlbumMapper.class).findById(id);
        if (album == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + id);
        }
        if (!userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅相册所有者可重命名");
        }
        String name = textBody(e).pathOptional("name").orElse(null);
        if (name != null) { name = name.trim(); }
        requireNonBlank(name, "name（body 字段）");
        requireNameLen(name, "相册名", 255);
        // 自审：相册名同款字符防护（与创建一致）
        requireSafeTagName(name);
        // 第292轮：存储绑定全量替换（缺失/null=清除绑定回落域默认；LOCAL 类型配置不特判——校验只看存在+enabled）。
        String profileId = textBody(e).pathOptional("storageProfileId").orElse(null);
        String prefix = textBody(e).pathOptional("storagePrefix").orElse(null);
        validateStorageBindingForUpdate(c, profileId, prefix);
        c.data().mapper(AlbumMapper.class).update(id, name);
        c.data().mapper(AlbumMapper.class).updateStorage(id, profileId, prefix);
        e.response().json(200, c.data().mapper(AlbumMapper.class).findById(id));
    }

    /** 第292轮：相册更新绑定校验——profile 存在性（400）+ enabled（422 与 createAlbum 同款）；prefix 禁穿越。
     *  storage SPI 未装配（storage-plugin 缺席）时不阻断，与 createAlbum 既有口径一致。 */
    private static void validateStorageBindingForUpdate(Ctx c, String profileId, String prefix) {
        if (profileId != null && !profileId.isBlank() && c.storageProfiles() != null) {
            var found = c.storageProfiles().find(profileId);
            if (found.isEmpty()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "所选存储配置不存在: " + profileId);
            }
            if (!found.get().enabled()) {
                throw new ApiException(ErrorCode.VALIDATION, "所选存储配置已停用: " + profileId);
            }
        }
        if (prefix != null && !prefix.isBlank()) {
            if (prefix.contains("..") || prefix.contains("\\") || prefix.startsWith("/")) {
                throw new ApiException(ErrorCode.VALIDATION,
                        "存储路径非法（禁 .. 反斜杠 开头斜杠）: " + prefix);
            }
        }
    }

/** 缩略图字节（服务端流式代理：预签名直链指向存储内网/回环地址，浏览器不可达——对齐 originalPhoto 与 media 插件的流式先例） */
    private static void thumb(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "photo id");
        Photo p = c.data().mapper(PhotoMapper.class).findById(id);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + id);
        }
        // 自审：读隔离（与 photoDetail 同款）+ full 参数（查看器原图画质，轮 113 缺口）
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor", "viewer");
        boolean full = "true".equals(e.request().queryParams().getOrDefault("full", "false"));
        boolean servingThumb = !full && p.getThumbKey() != null && !p.getThumbKey().isBlank();
        String key = servingThumb ? p.getThumbKey() : p.getObjectKey();
        // 第294轮：按行内 profile 路由读取（空=全局默认；绑定=对应 profile 存储）
        VisionObjectIO io = c.storage().ioFor(p.getStorageProfileId());
        try (java.io.InputStream in = io.readContent(key)) {
            byte[] bytes = com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
            e.response().raw(200, servingThumb ? "image/jpeg" : contentTypeOf(p.getFormat()), bytes);
        } catch (com.bb_docs.hermitix.server.api.http.PayloadTooLargeException tooLarge) {
            throw tooLarge;
        } catch (Exception ex) {
            throw new ApiException(ErrorCode.EXTERNAL, "缩略图读取失败: " + ex.getMessage());
        }
    }

    private static String contentTypeOf(String format) {
        String f = format == null ? "" : format.toLowerCase(java.util.Locale.ROOT);
        return switch (f) {
            case "jpg", "jpeg" -> "image/jpeg";
            case "png" -> "image/png";
            case "gif" -> "image/gif";
            case "webp" -> "image/webp";
            case "bmp" -> "image/bmp";
            case "heic" -> "image/heic";
            case "heif" -> "image/heif";
            case "tiff" -> "image/tiff";
            case "avif" -> "image/avif";
            case "jxl" -> "image/jxl";
            default -> "application/octet-stream";
        };
    }

    // ---------- 相册（VI-3） ----------

    /** 原图字节（导出用）：photo → gallery → viewer 角色；raw 字节返回。 */
    private static void originalPhoto(HttpExchange e, Ctx c) throws java.io.IOException {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "photo id");
        Photo p = c.data().mapper(PhotoMapper.class).findById(id);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + id);
        }
        // 自审：读隔离（与 photoDetail 同款——成员即可读）
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor", "viewer");
        // 第294轮：按行内 profile 路由读取（空=全局默认；绑定=对应 profile 存储）
        VisionObjectIO io = c.storage().ioFor(p.getStorageProfileId());
        try (java.io.InputStream in = io.readContent(p.getObjectKey())) {
            // P1-4：有界读替代 readAllBytes——超 128MB 上限即 413，不再整读穿堆
            byte[] bytes = com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
            e.response().raw(200, "application/octet-stream", bytes);
        } catch (com.bb_docs.hermitix.server.api.http.PayloadTooLargeException tooLarge) {
            // 先于宽泛 catch 重抛：尺寸守卫是 413 语义，不得被吞成 502「读取失败」
            throw tooLarge;
        } catch (Exception ex) {
            throw new ApiException(ErrorCode.EXTERNAL, "原图读取失败: " + ex.getMessage());
        }
    }
    private static void albums(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(AlbumMapper.class).listByUser(userId));
    }

    private static void createAlbum(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String name = textBody(e).pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        requireNameLen(name, "相册名", 255);
        // 自审：相册名同款字符防护（;;| 会破坏导出聚合/解析；与标签/分类策略一致）
        requireSafeTagName(name);
        // 第233轮·批G：新建相册可选对象存储与路径（空=域默认 + album/<id>/）
        String profileId = textBody(e).pathOptional("storageProfileId").orElse(null);
        String prefix = textBody(e).pathOptional("storagePrefix").orElse(null);
        validateStorageBinding(c, profileId, prefix);
        Album a = new Album();
        a.setId(UUID.randomUUID().toString());
        a.setUserId(userId);
        a.setName(name);
        a.setCreatedAt(LocalDateTime.now());
        a.setStorageProfileId(profileId);
        a.setStoragePrefix(prefix);
        c.data().mapper(AlbumMapper.class).insert(a);
        e.response().json(200, a);
    }

    /** 第233轮：存储绑定校验——profile 存在且 enabled；prefix 禁路径穿越。 */
        private static void validateStorageBinding(Ctx c, String profileId, String prefix) {
        if (profileId != null && !profileId.isBlank() && c.storageProfiles() != null) {
            var p = c.storageProfiles().find(profileId);
            if (p.isPresent() && !p.get().enabled()) {
                throw new ApiException(ErrorCode.VALIDATION, "所选存储配置已停用: " + profileId);
            }
        }
        if (prefix != null && !prefix.isBlank()) {
            if (prefix.contains("..") || prefix.contains("\\") || prefix.startsWith("/")) {
                throw new ApiException(ErrorCode.VALIDATION, "存储路径非法（禁 .. 反斜杠 开头斜杠）: " + prefix);
            }
        }
    }

private static void deleteAlbum(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        com.bb_docs.hermitix.vision.model.Album album = mapper.findById(id);
        if (album == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + id);
        }
        // 自审：授权校验补齐（原缺口：任意认证用户可删任意相册；相册为创建者私有）
        if (!userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅创建者可删除相册");
        }
        mapper.deletePhotos(id);
        mapper.delete(id);
        c.publish(new com.bb_docs.hermitix.server.api.event.ServerEvent.AlbumDeleted(id, userId, java.time.Instant.now()));
        e.response().noContent();
    }

    private static void albumPhotos(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        com.bb_docs.hermitix.vision.model.Album album = mapper.findById(id);
        if (!userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅相册所有者可查看");
        }
        // 第238轮·§3 空间密码：加锁相册的读端点一律验令牌（属主亦不豁免——设密即需解锁，
        // 防止已登录会话被他人翻看）；未解锁返回 423 Locked，前端据此弹密码框。
        requireAlbumUnlocked(e, id, album);
        e.response().json(200, mapper.listPhotos(id));
    }

    /** 第238轮：相册已加锁且请求未带有效解锁令牌 → 423 Locked（不透细节，防枚举）。 */
    private static void requireAlbumUnlocked(HttpExchange e, String id, com.bb_docs.hermitix.vision.model.Album album) {
        if (!album.isPasswordEnabled()) {
            return;
        }
        String token = e.request().header("X-Space-Unlock");
        if (com.bb_docs.hermitix.vision.service.AlbumUnlockRegistry.valid(id, token)) {
            return;
        }
        throw new ApiException(ErrorCode.LOCKED, "相册已加锁，请先解锁");
    }

    /** 第238轮：设/改空间密码（仅属主；密钥只写不回读；强度 6..128 与 auth 登录同档）。 */
    private static void setAlbumPassword(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        com.bb_docs.hermitix.vision.model.Album album = mapper.findById(id);
        if (album == null || !userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在或无权操作");
        }
        String raw = textBody(e).pathOptional("password").orElse(null);
        try {
            com.bb_docs.hermitix.server.api.security.Passwords.requireStrength(raw);
        } catch (IllegalArgumentException bad) {
            throw new ApiException(ErrorCode.VALIDATION, bad.getMessage());
        }
        mapper.setPassword(id, com.bb_docs.hermitix.server.api.security.Passwords.hash(raw));
        // 改密即吊销旧解锁态（防止改密后旧令牌仍有效）
        com.bb_docs.hermitix.vision.service.AlbumUnlockRegistry.revoke(id);
        c.publish(new com.bb_docs.hermitix.server.api.event.ServerEvent.AlbumPasswordChanged(
                id, userId, true, java.time.Instant.now()));
        e.response().json(200, java.util.Map.of("id", id, "hasPassword", true));
    }

    /** 第238轮：取消空间密码（仅属主）。 */
    private static void clearAlbumPassword(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        com.bb_docs.hermitix.vision.model.Album album = mapper.findById(id);
        if (album == null || !userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在或无权操作");
        }
        mapper.clearPassword(id);
        c.publish(new com.bb_docs.hermitix.server.api.event.ServerEvent.AlbumPasswordChanged(
                id, userId, false, java.time.Instant.now()));
        e.response().json(200, java.util.Map.of("id", id, "hasPassword", false));
    }

    /** 第238轮：查询是否加锁（只回布尔，绝不回哈希/明文）。 */
    private static void albumPasswordState(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        com.bb_docs.hermitix.vision.model.Album album = c.data().mapper(AlbumMapper.class).findById(id);
        if (album == null || !userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在或无权操作");
        }
        e.response().json(200, java.util.Map.of("id", id, "hasPassword", album.isPasswordEnabled()));
    }

    /** 第238轮：解锁 → 签发短期令牌（8h）；口令错误返回 423（不提示细节，防枚举）。 */
    private static void unlockAlbum(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        String raw = textBody(e).pathOptional("password").orElse(null);
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        com.bb_docs.hermitix.vision.model.Album album = mapper.findById(id);
        if (album == null || !userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在或无权操作");
        }
        if (!album.isPasswordEnabled()) {
            e.response().json(200, java.util.Map.of("locked", false));
            return;
        }
        if (raw == null || !com.bb_docs.hermitix.server.api.security.Passwords.verify(raw, album.getPasswordHash())) {
            throw new ApiException(ErrorCode.LOCKED, "口令不正确");
        }
        String token = com.bb_docs.hermitix.vision.service.AlbumUnlockRegistry.issue(id);
        c.publish(new com.bb_docs.hermitix.server.api.event.ServerEvent.UserLoggedIn(
                userId, "album:" + id, java.time.Instant.now()));
        e.response().json(200, java.util.Map.of(
                "locked", false, "token", token,
                "expiresInSeconds", com.bb_docs.hermitix.vision.service.AlbumUnlockRegistry.TTL_SECONDS()));
    }

    private static void addAlbumPhoto(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        String photoId = textBody(e).pathOptional("photoId").orElse(null);
        requireNonBlank(photoId, "photoId");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        com.bb_docs.hermitix.vision.model.Album album = mapper.findById(id);
        if (album == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + id);
        }
        if (!userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅相册所有者可操作");
        }
        if (c.data().mapper(PhotoMapper.class).findById(photoId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + photoId);
        }
        // 自审：幂等添加（uk_vision_album_photo 唯一索引——重复添加曾 500）
        boolean linked = mapper.listPhotos(id).stream().anyMatch(x -> x.getId().equals(photoId));
        if (!linked) {
            mapper.insertPhoto(UUID.randomUUID().toString(), id, photoId);
        }
        e.response().json(200, Map.of("albumId", id, "photoId", photoId, "alreadyLinked", linked));
    }

    private static void removeAlbumPhoto(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        String photoId = e.request().pathVar("photoId");
        requireNonBlank(photoId, "photoId");
        AlbumMapper mapper = c.data().mapper(AlbumMapper.class);
        com.bb_docs.hermitix.vision.model.Album album = mapper.findById(id);
        if (album == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + id);
        }
        if (!userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅相册所有者可操作");
        }
        c.data().mapper(AlbumMapper.class).deletePhoto(id, photoId);
        e.response().noContent();
    }

    // ---------- 分类（VI-5） ----------

    // ---------- 分类多级树（V7） ----------

    /** 分类树：平面全量（含 parent_id）原样返回，前端 buildTree 渲染；
     *  服务端只保数据契约，禁在 JSON 层重复建树（children 不进响应，避免两份真源）。 */
    /** 第249轮：相册内分类树（album_id 匹配；前端 buildTree 渲染「相册→分类→子分类」）。 */
    private static void albumCategories(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        Album album = c.data().mapper(AlbumMapper.class).findById(id);
        if (album == null || !userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + id);
        }
        e.response().json(200, c.data().mapper(CategoryMapper.class).listByAlbum(id));
    }

    /** 第249轮：在相册内建分类；parentId 可选（给了就是三级目录，必须同相册）。 */
    private static void createAlbumCategory(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "album id");
        Album album = c.data().mapper(AlbumMapper.class).findById(id);
        if (album == null || !userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + id);
        }
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        requireNameLen(name, "分类名", 255);
        String parentId = b.pathOptional("parentId").orElse(null);
        if (parentId != null && !parentId.isEmpty()) {
            Category parent = c.data().mapper(CategoryMapper.class).findById(parentId);
            if (parent == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "父分类不存在: " + parentId);
            }
            // 同相册校验：父分类必须属于同一相册（否则会跨相册成树）
            if (!id.equals(parent.getAlbumId())) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "父分类不属于该相册");
            }
        }
        Category cat = new Category();
        cat.setId(UUID.randomUUID().toString());
        cat.setUserId(userId);
        cat.setName(name);
        cat.setColor(b.pathOptional("color").orElse(null));
        cat.setAlbumId(id);
        cat.setParentId(parentId);
        cat.setCreatedAt(LocalDateTime.now());
        c.data().mapper(CategoryMapper.class).insert(cat);
        e.response().json(200, cat);
    }
    private static void categoryTree(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(CategoryMapper.class).listByUser(userId));
    }

    private static void categories(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(CategoryMapper.class).listByUser(userId));
    }

    private static void createCategory(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireNonBlank(name, "name");
        requireNameLen(name, "分类名", 255);
        Category cat = new Category();
        cat.setId(UUID.randomUUID().toString());
        cat.setUserId(userId);
        cat.setName(name);
        cat.setColor(b.pathOptional("color").orElse(null));
        // V7 多级树：parent_id 可选——传了必须存在（同图库校验在 gallery 变体验证；本端点按 user 维度）。
        String parentId = b.pathOptional("parentId").orElse(null);
        if (parentId != null && !parentId.isEmpty()) {
            com.bb_docs.hermitix.vision.model.Category parent = c.data().mapper(CategoryMapper.class).findById(parentId);
            if (parent == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "父分类不存在: " + parentId);
            }
        }
        cat.setParentId(parentId);
        // 第259轮·用户反馈「创建分类要在创建的位置显示」：显式 albumId（可选）——
        //  前端建子分类走本端点，不传 album_id 会让子分类「无家可归」（相册列表里根本不显示，
        //  用户看到的就是「建了的分类不在我建的位置」）。传了必须存在且同属主。
        String albumId = b.pathOptional("albumId").orElse(null);
        if (albumId != null && !albumId.isEmpty()) {
            com.bb_docs.hermitix.vision.model.Album alb = c.data().mapper(AlbumMapper.class).findById(albumId);
            if (alb == null || !userId.equals(alb.getUserId())) {
                throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + albumId);
            }
            cat.setAlbumId(albumId);
        }
        cat.setCreatedAt(LocalDateTime.now());
        c.data().mapper(CategoryMapper.class).insert(cat);
        e.response().json(200, cat);
    }

    private static void updateCategory(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "category id");
        CategoryMapper mapper = c.data().mapper(CategoryMapper.class);
        com.bb_docs.hermitix.vision.model.Category cat = mapper.findById(id);
        if (cat == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在: " + id);
        }
        // 自审：授权（创建者所有权；与批注同款模式）
        if (!userId.equals(cat.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅创建者可修改分类");
        }
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        String color = b.pathOptional("color").orElse(null);
        String parentId = b.pathOptional("parentId").orElse(null);
        if (name == null && color == null && parentId == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "无可更新字段（name/color/parentId）");
        }
        if (name != null) { requireNameLen(name, "分类名", 255); }
        // V7 多级树：parent_id 移动——非 null 才改；空串=移到根（显式语义，禁与「不改」混淆）。
        if (parentId != null) {
            if (!parentId.isEmpty()) {
                com.bb_docs.hermitix.vision.model.Category parent = mapper.findById(parentId);
                if (parent == null) {
                    throw new ApiException(ErrorCode.NOT_FOUND, "父分类不存在: " + parentId);
                }
                if (parent.getGalleryId() != null && !parent.getGalleryId().equals(cat.getGalleryId())) {
                    throw new ApiException(ErrorCode.BAD_REQUEST, "父分类须属于同一图库");
                }
                // 防环：新父不得命中自身子树（沿 parent 链上溯，LIMIT 兜底脏数据）
                List<com.bb_docs.hermitix.vision.model.Category> chain = new java.util.ArrayList<>();
                String cur = parentId;
                for (int guard = 0; guard < 64 && cur != null && !cur.isEmpty(); guard++) {
                    chain.add(mapper.findById(cur));
                    com.bb_docs.hermitix.vision.model.Category node = chain.get(chain.size() - 1);
                    cur = node == null ? null : node.getParentId();
                }
                if (CategoryTree.isDescendantOrSelf(parentId, id, chain)) {
                    throw new ApiException(ErrorCode.BAD_REQUEST, "不能移动到自身子孙节点下（防环）");
                }
            }
        }
        mapper.update(id, name, color, null, parentId);
        e.response().json(200, mapper.findById(id));
    }

    private static void deleteCategory(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "category id");
        CategoryMapper mapper = c.data().mapper(CategoryMapper.class);
        Category cat = mapper.findById(id);
        if (cat == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在: " + id);
        }
        // 自审：授权校验补齐（原缺口：任意认证用户可删任意图库的分类）
        // V7 订正（live 验证暴露）：用户级端点（POST /api/vision/categories）建的分类 gallery_id 为空，
        // 原 requireRole 对 null 图库必失败 → 该类分类恒 403 删不掉（自审计发现的既有缺陷）。
        // 授权口径分叉：有图库 → 图库角色；无图库 → 创建者所有权（与 updateCategory 同口径）。
        if (cat.getGalleryId() == null || cat.getGalleryId().isEmpty()) {
            if (!userId.equals(cat.getUserId())) {
                throw new ApiException(ErrorCode.FORBIDDEN, "仅创建者可删除分类");
            }
        } else {
            requireRole(c.data().mapper(GalleryMapper.class), cat.getGalleryId(), userId, "owner", "editor");
        }
        // V7 多级树：有直接子节点拒删（防孤儿；提示数量与处置路径）
        // V7 订正二（live 复验暴露）：用户级分类 gallery_id 为空 → listByGallery(null) 的
        // SQL NULL 比对恒空 → 子节点计数恒 0 → 删父守卫形同虚设。分类来源按图库有无分叉。
        List<com.bb_docs.hermitix.vision.model.Category> siblings =
            (cat.getGalleryId() == null || cat.getGalleryId().isEmpty())
                ? c.data().mapper(CategoryMapper.class).listByUser(cat.getUserId())
                : c.data().mapper(CategoryMapper.class).listByGallery(cat.getGalleryId());
        int kids = CategoryTree.childCount(siblings, id);
        if (kids > 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "该分类下有 " + kids + " 个子分类，请先移动或删除子分类");
        }
        mapper.deletePhotoLinks(id);
        mapper.delete(id);
        e.response().noContent();
    }

    /** 一键标记（批量、幂等）：已知照片插缺失行，不存在照片计入 unknown 不中断 */
    private static void markCategoryPhotos(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "category id");
        CategoryMapper mapper = c.data().mapper(CategoryMapper.class);
        com.bb_docs.hermitix.vision.model.Category cat = mapper.findById(id);
        if (cat == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在: " + id);
        }
        // 自审：授权（创建者所有权）
        if (!userId.equals(cat.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅创建者可操作分类");
        }
        List<String> photoIds = textBody(e).stringList("photoIds");
        if (photoIds.isEmpty()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 photoIds");
        }
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        List<String> known = photoIds.stream().filter(pid -> pm.findById(pid) != null).distinct().toList();
        int added = 0;
        if (!known.isEmpty()) {
            var existing = new java.util.HashSet<>(mapper.existingPhotoIds(id, known));
            for (String pid : known) {
                if (existing.contains(pid)) {
                    continue;
                }
                mapper.insertPhotoLink(UUID.randomUUID().toString(), id, pid);
                added++;
            }
        }
        List<String> unknown = photoIds.stream().filter(pid -> !known.contains(pid)).distinct().toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("categoryId", id);
        out.put("added", added);
        out.put("alreadyMarked", known.size() - added);
        out.put("unknown", unknown);
        e.response().json(200, out);
    }

    private static void unmarkCategoryPhoto(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        String photoId = e.request().pathVar("photoId");
        requireNonBlank(id, "category id");
        requireNonBlank(photoId, "photoId");
        CategoryMapper mapper = c.data().mapper(CategoryMapper.class);
        com.bb_docs.hermitix.vision.model.Category cat = mapper.findById(id);
        if (cat == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在: " + id);
        }
        if (!userId.equals(cat.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅创建者可操作分类");
        }
        c.data().mapper(CategoryMapper.class).deletePhotoLink(id, photoId);
        e.response().noContent();
    }

    // ---------- 详情聚合 + 批注（VI-6/VI-7） ----------

    private static void photoDetail(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "photo id");
        Photo p = c.data().mapper(PhotoMapper.class).findById(id);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + id);
        }
        // 自审：读接口跨用户隔离——photo → gallery → 成员（viewer 即可读）
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor", "viewer");
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("photo", p);
        out.put("categories", c.data().mapper(CategoryMapper.class).listByPhoto(id));
        out.put("annotations", c.data().mapper(AnnotationMapper.class).listByPhoto(id));
        // 第294轮：对外直链按行内 profile 分发（追加字段；失败不阻断详情——流式端点仍为主读取路径）
        out.put("url", photoUrlOrNull(c, p));
        e.response().json(200, out);
    }

    /**
     * 第294轮：对外直链按行内 profile 分发——S3=presign 直链；LOCAL=本地读取端点 URL
     * （admin 会话语义·披露 5；用户级场景登记后续）。URL 生成失败（降级/绑定不可解析）
     * 返回 null 不阻断详情读取。
     */
    private static String photoUrlOrNull(Ctx c, Photo p) {
        try {
            return c.storage().ioFor(p.getStorageProfileId()).presignGetUrl(p.getObjectKey(), c.cfg().s3PresignTtl());
        } catch (RuntimeException failure) {
            return null;
        }
    }

    /** 自审：列出照片批注（读隔离：图库成员 viewer+；导出链路调用点）。 */
    private static void listAnnotations(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String photoId = e.request().pathVar("id");
        requireNonBlank(photoId, "photo id");
        Photo p = c.data().mapper(PhotoMapper.class).findById(photoId);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + photoId);
        }
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor", "viewer");
        java.util.Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", c.data().mapper(AnnotationMapper.class).listByPhoto(photoId));
        e.response().json(200, out);
    }

    private static void createAnnotation(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String photoId = e.request().pathVar("id");
        requireNonBlank(photoId, "photo id");
        Photo p = c.data().mapper(PhotoMapper.class).findById(photoId);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + photoId);
        }
        // 自审：授权（图库成员可批注共享照片）
        requireRole(c.data().mapper(GalleryMapper.class), p.getGalleryId(), userId, "owner", "editor", "viewer");
        Body b = textBody(e);
        String body = b.pathOptional("body").orElse(null);
        requireNonBlank(body, "body");
        requireAnnoBodySize(body);
        java.util.Optional<Double> rx = b.num("regionX");
        java.util.Optional<Double> ry = b.num("regionY");
        java.util.Optional<Double> rw = b.num("regionW");
        java.util.Optional<Double> rh = b.num("regionH");
        boolean hasRegion = rx.isPresent() || ry.isPresent() || rw.isPresent() || rh.isPresent();
        if (hasRegion && !(rx.isPresent() && ry.isPresent() && rw.isPresent() && rh.isPresent())) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "区域批注需要 regionX/regionY/regionW/regionH 全部提供");
        }
        if (hasRegion && (rx.get() < 0 || rx.get() > 1 || ry.get() < 0 || ry.get() > 1
                || rw.get() <= 0 || rw.get() > 1 || rh.get() <= 0 || rh.get() > 1)) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "区域坐标需为归一化 0..1（w/h > 0）");
        }
        Annotation a = new Annotation();
        a.setId(UUID.randomUUID().toString());
        a.setPhotoId(photoId);
        a.setUserId(VisionGuard.userIdOf(e, c.auth()));
        a.setBody(body);
        if (hasRegion) {
            a.setRegionX(rx.get().floatValue());
            a.setRegionY(ry.get().floatValue());
            a.setRegionW(rw.get().floatValue());
            a.setRegionH(rh.get().floatValue());
        }
        LocalDateTime now = LocalDateTime.now();
        a.setCreatedAt(now);
        a.setUpdatedAt(now);
        c.data().mapper(AnnotationMapper.class).insert(a);
        e.response().json(200, a);
    }

    private static void updateAnnotation(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "annotation id");
        AnnotationMapper mapper = c.data().mapper(AnnotationMapper.class);
        com.bb_docs.hermitix.vision.model.Annotation anno = mapper.findById(id);
        if (anno == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "批注不存在: " + id);
        }
        // 自审：授权校验补齐（批注为创建者内容）
        if (!userId.equals(anno.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅创建者可修改批注");
        }
        String body = textBody(e).pathOptional("body").orElse(null);
        requireNonBlank(body, "body");
        requireAnnoBodySize(body);
        mapper.updateBody(id, body);
        e.response().json(200, mapper.findById(id));
    }

    private static void deleteAnnotation(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "annotation id");
        AnnotationMapper mapper = c.data().mapper(AnnotationMapper.class);
        com.bb_docs.hermitix.vision.model.Annotation anno = mapper.findById(id);
        if (anno == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "批注不存在: " + id);
        }
        // 自审：授权校验补齐（批注为创建者内容）
        if (!userId.equals(anno.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅创建者可删除批注");
        }
        mapper.delete(id);
        e.response().noContent();
    }

    // ---------- 格式转换/规格化（VI-12） ----------

    private static void convertPhoto(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "photo id");
        Photo src = c.data().mapper(PhotoMapper.class).findById(id);
        if (src == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + id);
        }
        // 自审：授权（转换修改派生对象——editor 及以上）
        requireRole(c.data().mapper(GalleryMapper.class), src.getGalleryId(), userId, "owner", "editor");
        // 第294轮：按行内 profile 路由（绑定行不受全局降级阻断；未绑定行降级口径不变）
        VisionObjectIO io = c.storage().ioFor(src.getStorageProfileId());
        if (io.isDegraded()) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法转换");
        }
        Body b = textBody(e);
        String format = b.pathOptional("format").orElse(null);
        requireNonBlank(format, "format");
        String norm = format.trim().toLowerCase(Locale.ROOT);
        if ("jpeg".equals(norm)) {
            norm = "jpg";
        }
        Integer quality = b.num("quality").map(Double::intValue).orElse(null);
        Integer maxWidth = b.num("maxWidth").map(Double::intValue).orElse(null);
        Integer maxHeight = b.num("maxHeight").map(Double::intValue).orElse(null);
        if (quality != null && (quality < 1 || quality > 100)) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "quality 需在 1..100");
        }
        if ((maxWidth != null && maxWidth < 1) || (maxHeight != null && maxHeight < 1)) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "maxWidth/maxHeight 需 >= 1");
        }
        try {
            VisionConvertService.Result r = c.convert().convert(src, norm, quality, maxWidth, maxHeight,
                    io::readContent, io::put);
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("photo", r.photo());
            out.put("reused", r.reused());
            e.response().json(200, out);
        } catch (IllegalArgumentException failure) {
            throw new ApiException(ErrorCode.VALIDATION, String.valueOf(failure.getMessage()));
        } catch (IllegalStateException failure) {
            throw new ApiException(ErrorCode.INTERNAL, String.valueOf(failure.getMessage()));
        }
    }

    // ---------- 上传入库（VI-11） ----------

    private static void uploadPhoto(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        String filename = q.get("filename");
        requireNonBlank(filename, "filename（query 参数）");
        byte[] body = e.request().body();
        String userId = VisionGuard.userIdOf(e, c.auth());
        String galleryId = VisionGuard.resolveGalleryId(c.data(), q.get("galleryId"), userId, c.cfg().visionPrefix(), "owner", "editor");
        String categoryId = blankToNull(q.get("categoryId"));
        // 第294轮·绑定路由：albumId → 相册存储绑定=新写入目标（未绑定=全局默认，现行为不变）
        VisionUploadService.AlbumTarget target = resolveAlbumTarget(c, userId, blankToNull(q.get("albumId")));
        VisionObjectIO io = c.storage() == null ? null
                : c.storage().ioFor(target == null ? null : target.storageProfileId());
        if (io == null || io.isDegraded()) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法上传");
        }
        try {
            Photo p = c.upload().upload(filename, body, userId, galleryId, categoryId, io::put, target);
            e.response().json(200, p);
        } catch (IllegalArgumentException failure) {
            throw new ApiException(ErrorCode.VALIDATION, String.valueOf(failure.getMessage()));
        } catch (IllegalStateException failure) {
            throw new ApiException(ErrorCode.INTERNAL, String.valueOf(failure.getMessage()));
        }
    }

    /**
     * 第294轮：相册上传目标解析——相册须存在且属上传者为本人（相册创建者私有，同 deleteAlbum 口径）；
     * 绑定 → target（profile + 前缀：显式 prefix 优先，空回落 album/<id>/）；未绑定 → profile/prefix 空（全局默认）。
     */
    private static VisionUploadService.AlbumTarget resolveAlbumTarget(Ctx c, String userId, String albumId) {
        if (albumId == null) {
            return null;
        }
        Album album = c.data().mapper(AlbumMapper.class).findById(albumId);
        if (album == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "相册不存在: " + albumId);
        }
        if (!userId.equals(album.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅相册所有者可上传到该相册");
        }
        String profileId = blankToNull(album.getStorageProfileId());
        String prefix = null;
        if (profileId != null) {
            String albumPrefix = blankToNull(album.getStoragePrefix());
            prefix = albumPrefix != null ? albumPrefix : "album/" + album.getId() + "/";
            // 目录前缀规范化：无尾斜杠的前缀会与文件名粘连（目录段歧义）——补齐
            if (!prefix.endsWith("/")) {
                prefix = prefix + "/";
            }
        }
        return new VisionUploadService.AlbumTarget(albumId, profileId, prefix);
    }

    /**
     * VC-18→VIS-35 行为变更：删除照片=软删进回收站（30 天保留、可还原；owner/editor 权限不变）。
     * 原硬删级联（对象+批注/分类/标签/相册链接+行）移入彻底删路径 DELETE /api/vision/trash/{photoId}；
     * 软删不触碰存储/关联。COM-05 B3：ServerEvent 已扩 TrashCreated（sealed 扩展一批完成）——
     * 软删经 trash(pid, actor) 发布入站事件（G5 起点；幂等=仅首次软删发）。
     */
    private static void deletePhoto(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String pid = e.request().pathVar("photoId");
        requireNonBlank(pid, "photo id");
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        Photo p = pm.findById(pid);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + pid);
        }
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, p.getGalleryId(), userId, "owner", "editor");
        e.response().json(200, com.bb_docs.hermitix.vision.service.VisionTrashService.of(c.data(), c.storage(), c.events()).trash(pid, userId));
    }
    /** VC-17：客户端上传 HEIC 预览 JPEG（WIC 转码），登记为该照片的缩略图源。 */
    private static void thumbSource(HttpExchange e, Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String pid = e.request().pathVar("photoId");
        requireNonBlank(pid, "photo id");
        PhotoMapper pm = c.data().mapper(PhotoMapper.class);
        Photo p = pm.findById(pid);
        if (p == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "照片不存在: " + pid);
        }
        GalleryMapper gm = c.data().mapper(GalleryMapper.class);
        requireRole(gm, p.getGalleryId(), userId, "owner", "editor");
        byte[] body = e.request().body();
        if (body.length < 4 || (body[0] & 0xFF) != 0xFF || (body[1] & 0xFF) != 0xD8) {
            throw new ApiException(ErrorCode.VALIDATION, "预览图必须为 JPEG（FFD8 头校验失败）");
        }
        // 第294轮：按行内 profile 路由（预览写入 + 旧缩略图清理同存储）
        VisionObjectIO io = c.storage().ioFor(p.getStorageProfileId());
        if (io.isDegraded()) {
            throw new ApiException(ErrorCode.EXTERNAL, "对象存储不可用，无法写入预览");
        }
        String key = p.getObjectKey() + ".preview.jpg";
        // 自审：换键前回收旧缩略图对象（否则旧 .thumb.jpg 成孤儿——确定性键本身覆盖幂等）
        String staleThumb = p.getThumbKey();
        io.put(key, body, "image/jpeg");
        pm.setThumbKey(pid, key);
        if (staleThumb != null && !staleThumb.isBlank() && !staleThumb.equals(key)) {
            try {
                io.deleteObject(staleThumb);
            } catch (Exception staleFailure) {
                // 旧对象清理失败不阻断（预览已生效）
            }
        }
        e.response().json(200, pm.findById(pid));
    }
    // ---------- 工具 ----------

    private record Body(JsonNode node) {
        java.util.Optional<String> pathOptional(String field) {
            JsonNode v = node == null ? null : node.get(field);
            return v == null || v.isNull() || v.asText().isBlank()
                    ? java.util.Optional.empty()
                    : java.util.Optional.of(v.asText());
        }

        /** 字符串数组字段（批量标记 photoIds） */
        List<String> stringList(String field) {
            JsonNode arr = node == null ? null : node.get(field);
            if (arr == null || !arr.isArray()) {
                return List.of();
            }
            List<String> out = new java.util.ArrayList<>();
            arr.forEach(v -> {
                if (v != null && !v.isNull() && !v.asText().isBlank()) {
                    out.add(v.asText());
                }
            });
            return out;
        }

        /** 数值字段（批注归一化区域）：仅接受 JSON number */
        java.util.Optional<Double> num(String field) {
            JsonNode v = node == null ? null : node.get(field);
            if (v == null || v.isNull() || !v.isNumber()) {
                return java.util.Optional.empty();
            }
            return java.util.Optional.of(v.asDouble());
        }
    }

    /** 时间线组合筛选参数（VI-9）：全部可选，any()=至少一个筛选生效 */
    private record Filters(String categoryId, Boolean uncategorized, String from, String to, String format, String q, String tagId, String albumId) {
        static Filters of(HttpExchange e) {
            Map<String, String> q = e.request().queryParams();
            String rawUnc = q.get("uncategorized");
            Boolean uncategorized = rawUnc == null || rawUnc.isBlank() ? null : Boolean.valueOf(rawUnc.trim());
            return new Filters(blankToNull(q.get("categoryId")), uncategorized, requireDate(blankToNull(q.get("from"))),
                    requireDate(blankToNull(q.get("to"))), blankToNull(q.get("format")), escapeLike(blankToNull(q.get("q"))), blankToNull(q.get("tagId")), blankToNull(q.get("albumId")));
        }

        boolean any() {
            return categoryId != null || uncategorized != null || from != null || to != null || format != null || q != null || tagId != null || albumId != null;
        }
    }

    /** 自审：LIKE 通配符转义（用户搜 % 时此前匹配全部照片——语义错误）。
     *  转义符取 #（H2 与 MySQL 双兼容：反斜杠在两者方言中解析不同）。
     *  顺序：先转义转义符本体，再转义 % 与 _；XML 对应加 ESCAPE '#'。 */
    /** 自审：日期参数格式校验（yyyy-MM-dd）——畸形值此前直达 SQL 比较触发 500。 */
    private static String requireDate(String v) {
        if (v == null || v.isBlank()) {
            return null;
        }
        try {
            LocalDate.parse(v.trim());
        } catch (Exception e) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "日期格式须为 yyyy-MM-dd: " + v);
        }
        return v.trim();
    }

    private static String escapeLike(String q) {
        if (q == null) {
            return null;
        }
        return q.replace("#", "##").replace("%", "#%").replace("_", "#_");
    }

    private static Body textBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            return new Body(null);
        }
        try {
            return new Body(JSON.readTree(raw));
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static String blankToNull(String v) {
        return v == null || v.isBlank() ? null : v.trim();
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }

    /** 自审：批注正文字节上限（MySQL TEXT=65535；H2 无此限制测不出——超限曾直接 500） */
    private static void requireAnnoBodySize(String body) {
        if (body != null && body.getBytes(java.nio.charset.StandardCharsets.UTF_8).length > 60000) {
            throw new ApiException(ErrorCode.VALIDATION, "批注内容过长（最大 60000 字节）");
        }
    }

    private static void requireNameLen(String v, String what, int max) {
        // 第229轮 Q1 裁决：名称统一拒空 + 分隔符/控制字符（Names），再校长度。
        Names.requireSafe(v, what);
        if (v.length() > max) {
            throw new ApiException(ErrorCode.VALIDATION, what + "过长（最大 " + max + " 字符）");
        }
    }

    private static int intOf(String v, int def) {
        if (v == null || v.isBlank()) {
            return def;
        }
        try {
            return Integer.parseInt(v.trim());
        } catch (NumberFormatException nfe) {
            return def;
        }
    }

    private static int clamp(int v, int min, int max) {
        return Math.max(min, Math.min(max, v));
    }
}
