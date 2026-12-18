package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookCategoryMapper;
import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.ProgressMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.model.BookCategory;
import com.bb_docs.hermitix.book.model.BookCategoryLink;
import com.bb_docs.hermitix.book.model.ReadingProgress;
import com.bb_docs.hermitix.book.service.BookAudioFormats;
import com.bb_docs.hermitix.book.service.BookAudioProbeService;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookFormats;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import com.bb_docs.hermitix.server.api.http.Names;

/**
 * book 端点装配（M3，docs/05 BK-1~4）：宿主统一信封（json() 只写 data）。
 * 上传走 raw body（octet-stream），query 携带元数据；阅读=预签名直链（PDF 直开/EPUB epubjs）。
 * SEC-04/06 属主隔离：书架/详情/阅读/进度读写一律按 Principal.userId 限定（Visible 系 mapper），
 * 上传 dedup 只比本人书架；非属主=不可见=404（book 契约表无 403）。
 */
final class BookEndpoints {

    private static final Logger LOG = LoggerFactory.getLogger(BookEndpoints.class);

    private static final ObjectMapper JSON = new ObjectMapper();

    /**
     * 第292轮：对象 purge 缝（MusicScanService.KeyLister 同例）——生产 = BookStorage.delete
     * （S3 deleteObject，对象不存在幂等容忍）；测试用内存替身驱动（不连 S3）。
     */
    interface ObjectPurger {
        void delete(String key);
    }

    record Ctx(DataAccess data, BookConfig cfg, BookStorage storage, AuthService auth,
               com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles,
               ObjectPurger purger) {

        /** 第292轮兼容构造：purge 缝默认走真实存储 delete（生产装配与旧调用点不破）。 */
        Ctx(DataAccess data, BookConfig cfg, BookStorage storage, AuthService auth,
            com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles) {
            this(data, cfg, storage, auth, storageProfiles,
                    storage == null ? key -> {
            } : storage::delete);
        }
    }

    private BookEndpoints() {
    }

    static void register(Router router, Ctx c) {
        Middleware guard = BookGuard.guard(c.auth());

        router.post("/api/books/upload", guard, e -> upload(e, c));
        router.get("/api/books", guard, e -> shelf(e, c));
        router.get("/api/books/{id}", guard, e -> getBook(e, c));
        router.get("/api/books/{id}/read", guard, e -> read(e, c));
    router.get("/api/books/{id}/content", guard, e -> content(e, c));
        router.get("/api/books/{id}/progress", guard, e -> getProgress(e, c));
        router.put("/api/books/{id}/progress", guard, e -> saveProgress(e, c));
        // V2（第 187 轮）：书籍多级分类——静态段必须先于 /api/books/{id} 注册。
        router.get("/api/books/categories/tree", guard, e -> categoryTree(e, c));
        router.post("/api/books/categories/tree", guard, e -> createCategory(e, c));

        // 第240轮·§3 空间密码（书籍分类）
        router.put("/api/books/categories/tree/{id}/password", guard, e -> setCategoryPassword(e, c));
        router.delete("/api/books/categories/tree/{id}/password", guard, e -> clearCategoryPassword(e, c));
        router.get("/api/books/categories/tree/{id}/password", guard, e -> categoryPasswordState(e, c));
        router.post("/api/books/categories/tree/{id}/unlock", guard, e -> unlockCategory(e, c));
        router.put("/api/books/categories/tree/{id}", guard, e -> updateCategory(e, c));
        router.delete("/api/books/categories/tree/{id}", guard, e -> deleteCategory(e, c));
        router.post("/api/books/{id}/categories/{catId}", guard, e -> linkBookCategory(e, c));
        // 第252轮：删除书籍（审核暴露的缺口）
        router.delete("/api/books/{id}", guard, e -> deleteBook(e, c));
        router.delete("/api/books/{id}/categories/{catId}", guard, e -> unlinkBookCategory(e, c));
        router.get("/api/books/{id}/categories", guard, e -> bookCategories(e, c));
    }


    // ---------- V2 书籍多级分类（第 187 轮·IA 各域多级分类 book 域）----------

    /** V2：聚合分类及其全部子孙 id（环保护 64 步）；categoryId 空/不存在 → null（不筛）。 */
    private static List<String> collectCategorySubtree(Ctx c, String categoryId) {
        if (categoryId == null || categoryId.isEmpty()) {
            return null;
        }
        BookCategoryMapper cm = c.data().mapper(BookCategoryMapper.class);
        if (cm.findById(categoryId) == null) {
            return null;
        }
        List<BookCategory> all = cm.findAll();
        java.util.Map<String, List<String>> childMap = new java.util.HashMap<>();
        for (BookCategory cat : all) {
            if (cat.getParentId() != null) {
                childMap.computeIfAbsent(cat.getParentId(), k -> new java.util.ArrayList<>()).add(cat.getId());
            }
        }
        java.util.LinkedHashSet<String> ids = new java.util.LinkedHashSet<>();
        java.util.Deque<String> queue = new java.util.ArrayDeque<>();
        queue.add(categoryId);
        int guard = 0;
        while (!queue.isEmpty() && guard++ < 4096) {
            String cur = queue.poll();
            if (ids.add(cur)) {
                queue.addAll(childMap.getOrDefault(cur, List.of()));
            }
        }
        return new java.util.ArrayList<>(ids);
    }
    private static void categoryTree(HttpExchange e, Ctx c) {
        e.response().json(200, BookCategoryTree.buildTree(
                c.data().mapper(BookCategoryMapper.class).findAll()));
    }

    private static void createCategory(HttpExchange e, Ctx c) {
        JsonNode body = jsonBody(e);
        String name = body.path("name").asText(null);
        if (name == null || name.isEmpty()) {
            throw new ApiException(ErrorCode.VALIDATION, "分类名不能为空");
        }
        Names.requireSafe(name, "分类名");
        if (name.length() > 128) {
            throw new ApiException(ErrorCode.VALIDATION, "分类名过长（最大 128 字符，数据库列宽）");
        }
        Names.requireSafe(name, "分类名");
        String parentId = body.path("parentId").asText(null);
        BookCategoryMapper cm = c.data().mapper(BookCategoryMapper.class);
        if (parentId != null && !parentId.isEmpty() && cm.findById(parentId) == null) {
            throw new ApiException(ErrorCode.VALIDATION, "父分类不存在: " + parentId);
        }
        // 第235轮·批H：分类可选绑定对象存储与路径
        String profileId = body.path("storageProfileId").asText(null);
        String prefix = body.path("storagePrefix").asText(null);
        validateStorageBinding(c, profileId, prefix, "分类");
        BookCategory cat = new BookCategory();
        cat.setId(UUID.randomUUID().toString());
        cat.setUserId(BookGuard.userIdOf(e, c.auth()));
        cat.setName(name);
        cat.setParentId(parentId == null || parentId.isEmpty() ? null : parentId);
        cat.setCreatedAt(LocalDateTime.now());
        cat.setStorageProfileId(profileId);
        cat.setStoragePrefix(prefix);
        cm.insert(cat);
        e.response().json(201, cat);
    }

    /** 第240轮·§3 空间密码：设/改分类口令（仅属主）。 */
    private static void setCategoryPassword(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.book.model.BookCategory cat = ownedCategory(e, c);
        String raw = textOf(jsonBody(e), "password");
        requirePwStrength(raw);
        c.data().mapper(com.bb_docs.hermitix.book.mapper.BookCategoryMapper.class)
                .setPassword(cat.getId(), com.bb_docs.hermitix.server.api.security.Passwords.hash(raw));
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("book:category:" + cat.getId());
        e.response().json(200, Map.of("id", cat.getId(), "hasPassword", true));
    }

    /** 第240轮：取消分类口令（仅属主）。 */
    private static void clearCategoryPassword(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.book.model.BookCategory cat = ownedCategory(e, c);
        c.data().mapper(com.bb_docs.hermitix.book.mapper.BookCategoryMapper.class).clearPassword(cat.getId());
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("book:category:" + cat.getId());
        e.response().json(200, Map.of("id", cat.getId(), "hasPassword", false));
    }

    /** 第240轮：查询是否加锁（只回布尔）。 */
    private static void categoryPasswordState(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.book.model.BookCategory cat = ownedCategory(e, c);
        e.response().json(200, Map.of("id", cat.getId(), "hasPassword", cat.isPasswordEnabled()));
    }

    /** 第240轮：解锁 → 签发短期令牌（8h）；错口令 423。 */
    private static void unlockCategory(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.book.model.BookCategory cat = ownedCategory(e, c);
        if (!cat.isPasswordEnabled()) {
            e.response().json(200, Map.of("locked", false));
            return;
        }
        String raw = textOf(jsonBody(e), "password");
        if (raw == null || !com.bb_docs.hermitix.server.api.security.Passwords.verify(raw, cat.getPasswordHash())) {
            throw new ApiException(ErrorCode.LOCKED, "口令不正确");
        }
        String token = com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.issue("book:category:" + cat.getId());
        e.response().json(200, Map.of("locked", false, "token", token,
                "expiresInSeconds", com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.TTL_SECONDS));
    }

    /** 第240轮：属主校验（非属主/不存在一律 404）。 */
    private static com.bb_docs.hermitix.book.model.BookCategory ownedCategory(HttpExchange e, Ctx c) {
        String userId = BookGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        if (id == null || id.isBlank()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在或无权操作");
        }
        com.bb_docs.hermitix.book.model.BookCategory cat =
                c.data().mapper(com.bb_docs.hermitix.book.mapper.BookCategoryMapper.class).findById(id);
        if (cat == null || !userId.equals(cat.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在或无权操作");
        }
        return cat;
    }

    /** book-sec2 批（SEC-04 同族收口）：分类链接端点的分类从属校验——路径变量为 catId，
     * ownedCategory 取 id 无法直用；口径一致：非属主/不存在=404（book 契约表无 403）。 */
    private static void requireOwnedCategory(HttpExchange e, Ctx c) {
        String userId = BookGuard.userIdOf(e, c.auth());
        String catId = e.request().pathVar("catId");
        BookCategory cat = c.data().mapper(BookCategoryMapper.class).findById(catId);
        if (cat == null || !userId.equals(cat.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "分类不存在或无权操作");
        }
    }

    /** 第240轮：口令强度 6..128。 */
    private static void requirePwStrength(String raw) {
        try {
            com.bb_docs.hermitix.server.api.security.Passwords.requireStrength(raw);
        } catch (IllegalArgumentException bad) {
            throw new ApiException(ErrorCode.VALIDATION, bad.getMessage());
        }
    }

    /** 第240轮：取 JSON 体字段文本（缺失=null）。 */
    private static String textOf(JsonNode body, String field) {
        return body == null ? null : (body.path(field).isTextual() ? body.path(field).asText() : null);
    }

    /** 第235轮·批H：存储绑定校验（三域共用规则：停用拒用 + 路径禁穿越）。 */
    private static void validateStorageBinding(Ctx c, String profileId, String prefix, String what) {
        if (profileId != null && !profileId.isBlank()) {
            var found = c.storageProfiles() == null
                    ? java.util.Optional.<com.bb_docs.hermitix.server.api.storage.StorageProfileView>empty()
                    : c.storageProfiles().find(profileId);
            if (found.isPresent() && !found.get().enabled()) {
                throw new ApiException(ErrorCode.VALIDATION, "所选存储配置已停用: " + profileId);
            }
        }
        if (prefix != null && !prefix.isBlank()
                && (prefix.contains("..") || prefix.contains("\\") || prefix.startsWith("/"))) {
            throw new ApiException(ErrorCode.VALIDATION,
                    what + "存储路径非法（禁 .. 反斜杠 开头斜杠）: " + prefix);
        }
    }

    private static void updateCategory(HttpExchange e, Ctx c) {
        // 安全收口（SEC-04 同型，docs-security 批基线，boo-audio 批顺带）：PUT 原无属主校验
        // （任何认证用户可改他人分类）→ 对齐四密码路由走 ownedCategory（非属主/不存在=404，
        // book 契约表无 403）。
        BookCategory cur = ownedCategory(e, c);
        String id = cur.getId();
        BookCategoryMapper cm = c.data().mapper(BookCategoryMapper.class);
        JsonNode body = jsonBody(e);
        String name = body.path("name").asText(null);
        if (name != null && !name.isEmpty()) {
            if (name.length() > 128) {
                throw new ApiException(ErrorCode.VALIDATION, "分类名过长（最大 128 字符，数据库列宽）");
            }
            Names.requireSafe(name, "分类名");
            cur.setName(name);
        }
        String parentId = body.path("parentId").asText(null);
        if (parentId != null) {
            // 防环：目标节点不得是自身或自身后代（上溯自身链判重，64 步上限）
            String probe = parentId.isEmpty() ? null : parentId;
            String cursor = probe;
            int steps = 0;
            while (cursor != null && steps < 64) {
                if (cursor.equals(id)) {
                    throw new ApiException(ErrorCode.VALIDATION, "父分类不能是自身或其子孙（防环）");
                }
                BookCategory up = cm.findById(cursor);
                cursor = up == null ? null : up.getParentId();
                steps++;
            }
            cur.setParentId(probe);
        }
        cm.update(cur);
        e.response().json(200, cur);
    }

    private static void deleteCategory(HttpExchange e, Ctx c) {
        // 安全收口（SEC-04 同型）：DELETE 原无属主校验（任何认证用户可删他人分类）→
        // ownedCategory（非属主=404）；关联清理与子分类闸门语义不变。
        BookCategory cur = ownedCategory(e, c);
        String id = cur.getId();
        BookCategoryMapper cm = c.data().mapper(BookCategoryMapper.class);
        if (cm.countChildren(id) > 0) {
            throw new ApiException(ErrorCode.VALIDATION, "该分类下有子分类，请先删除或移动子分类");
        }
        // 关联清理：摘除该分类下全部书籍关联（保留书籍本身）。
        for (String bookId : cm.bookIdsByCategory(id)) {
            cm.deleteLink(bookId, id);
        }
        int rows = cm.deleteById(id);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("deleted", id);
        out.put("rows", rows);
        e.response().json(200, out);
    }

    private static void linkBookCategory(HttpExchange e, Ctx c) {
        String bookId = e.request().pathVar("id");
        String catId = e.request().pathVar("catId");
        requireNonBlank(bookId, "book id");
        requireNonBlank(catId, "category id");
        String userId = BookGuard.userIdOf(e, c.auth());
        BookCategoryMapper cm = c.data().mapper(BookCategoryMapper.class);
        if (c.data().mapper(BookMapper.class).findByIdVisible(bookId, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + bookId);
        }
        // 安全收口（SEC-04 同族，book-sec2 批）：原仅查分类存在未查属主（A 可把书链入 B 的分类=引用注入）
        // → ownedCategory 口径：非属主/不存在=404；书从属校验保持不变。
        requireOwnedCategory(e, c);
        boolean exists = cm.linksByBook(bookId).stream()
                .anyMatch(l -> catId.equals(l.getCategoryId()));
        if (!exists) {
            BookCategoryLink link = new BookCategoryLink();
            link.setId(UUID.randomUUID().toString());
            link.setBookId(bookId);
            link.setCategoryId(catId);
            cm.insertLink(link);
        }
        e.response().json(200, Map.of("linked", catId));
    }

    private static void unlinkBookCategory(HttpExchange e, Ctx c) {
        String bookId = e.request().pathVar("id");
        String catId = e.request().pathVar("catId");
        requireNonBlank(bookId, "book id");
        requireNonBlank(catId, "category id");
        // 安全收口（SEC-04 同族，book-sec2 批）：原零校验（任何认证用户可摘除任意书/分类链接）→
        // 与 link 端点对称双侧从属：书可见（findByIdVisible）+ 分类属主，非属主/不存在=404。
        String userId = BookGuard.userIdOf(e, c.auth());
        if (c.data().mapper(BookMapper.class).findByIdVisible(bookId, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + bookId);
        }
        requireOwnedCategory(e, c);
        c.data().mapper(BookCategoryMapper.class).deleteLink(bookId, catId);
        e.response().json(200, Map.of("unlinked", catId));
    }

    /** 第252轮·审核暴露的缺口：删除书籍（此前无 DELETE 端点，数据只能走 DB）。
     *  SEC-04：属主校验走 findByIdVisible；删前解绑全部分类关联（禁孤儿链接）。 */
    private static void deleteBook(HttpExchange e, Ctx c) {
        String userId = BookGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        Book book = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (book == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书籍不存在: " + id);
        }
        // BOO-21：删书同时失效章节探测缓存（media deleteMedia purge 同例：对象 gone → 陈旧章节不得继续服务）。
        BookAudioProbeService.invalidate(book.getObjectKey());
        // 第292轮（books-verify ④）：book_progress 此前删书不级联（ProgressMapper 无 deleteByBook → 删书留孤儿进度行）。
        // 补级联；随行李删除 + 书籍本体同一事务（music deleteTrack audit-286 I1-1/I1-2 同事务纪律，DataAccess.inTx SPI 事务原语）。
        c.data().inTx(() -> {
            for (BookCategoryLink link : c.data().mapper(BookCategoryMapper.class).linksByBook(id)) {
                c.data().mapper(BookCategoryMapper.class).deleteLink(id, link.getCategoryId());
            }
            // BOO-04：书签/笔记级联清理（防孤儿行，对齐上方解绑分类链接的既有惯例）。
            c.data().mapper(com.bb_docs.hermitix.book.mapper.BookBookmarkMapper.class).deleteByBook(id);
            c.data().mapper(com.bb_docs.hermitix.book.mapper.BookNoteMapper.class).deleteByBook(id);
            // 第292轮（books-verify ④）：阅读进度随行清理（防孤儿行）。
            c.data().mapper(ProgressMapper.class).deleteByBook(id);
            c.data().mapper(BookMapper.class).delete(id);
        });
        // 第292轮：对象 purge（seed-data 产品观察 a——残留对象=存储泄漏，复播种无从识别残留；38≠36 同族）。
        // media deleteMedia purge 分支同口径先例；对象键真值 = book.object_key（上传写入，NOT NULL 唯一键）。
        // DB 删除后才 purge（保守面：DB 行确删成功才 purge）；purge 失败不阻断——告警日志 + 响应披露，
        // 禁静默；对象不存在=幂等容忍。
        String objectKey = book.getObjectKey();
        String purgeError = null;
        if (objectKey == null || objectKey.isBlank()) {
            purgeError = "书籍缺少对象键（schema NOT NULL，防御兜底）";
            LOG.warn("deleteBook 对象 purge 跳过：bookId={} 无对象键", id);
        } else {
            try {
                c.purger().delete(objectKey);
            } catch (RuntimeException purgeFailure) {
                purgeError = String.valueOf(purgeFailure.getMessage());
                LOG.warn("deleteBook 对象 purge 失败（DB 已删，残留对象无从识别）bookId={} key={} detail={}",
                        id, objectKey, purgeError);
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("bookId", id);
        out.put("objectKey", objectKey);
        out.put("purged", purgeError == null);
        if (purgeError != null) {
            out.put("purgeError", purgeError);
        }
        e.response().json(200, out);
    }

    private static void bookCategories(HttpExchange e, Ctx c) {
        String bookId = e.request().pathVar("id");
        requireNonBlank(bookId, "book id");
        // 安全收口（SEC-04 同族，book-sec2 批）：原零校验（任何认证用户可枚举任意书的分类链接）→
        // book 域惯例书可见校验：非属主/不存在=404（与其余 /api/books/{id}/* 端点同口径）。
        String userId = BookGuard.userIdOf(e, c.auth());
        if (c.data().mapper(BookMapper.class).findByIdVisible(bookId, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + bookId);
        }
        e.response().json(200, c.data().mapper(BookCategoryMapper.class).linksByBook(bookId));
    }

    // ---------- 上传入库（BK-1，raw body 直传 S3） ----------

    private static void upload(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        String title = q.get("title");
        requireNonBlank(title, "title");
        String author = q.get("author");
        // BOO-11/BOO-21：电子书白名单（BookFormats，冻结文件）与有声书白名单（BookAudioFormats）互不隶属——
        // 声明音频族走音频侧，否则走电子书侧；两侧皆否 → 400（准入文本合并列出）。Won' MOBI/AZW3 两侧皆不在列 = 400。
        String declared = q.get("format") == null ? null : q.get("format").trim().toLowerCase(Locale.ROOT);
        boolean audio = BookAudioFormats.isAudio(declared);
        String format = audio ? declared : BookFormats.normalize(declared);
        if (format == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 format（" + BookAudioFormats.acceptanceText() + "）");
        }
        byte[] body = e.request().body();
        if (body == null || body.length == 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 octet-stream 书本文件）");
        }
        if (body.length > c.cfg().uploadMaxBytes()) {
            throw new ApiException(ErrorCode.VALIDATION, "文件超过上传上限（" + c.cfg().uploadMaxBytes() + " 字节）");
        }
        String userId = BookGuard.userIdOf(e, c.auth());
        String key = c.cfg().bookPrefix() + userId + "/" + UUID.randomUUID() + "." + format;
        // 幂等校验：同内容对象键为随机 UUID，重复校验按 title+author+size 现查（SEC-06：只比本人书架）
        BookMapper mapper = c.data().mapper(BookMapper.class);
        List<Book> dup = mapper.searchVisible(userId, title, null, null, 50, 0);
        for (Book b : dup) {
            if (b.getTitle().equalsIgnoreCase(title)
                    && (author == null || author.isBlank() || author.equalsIgnoreCase(b.getAuthor() == null ? "" : b.getAuthor()))
                    && b.getFileSize() != null && b.getFileSize() == body.length) {
                throw new ApiException(ErrorCode.CONFLICT, "同名同大小的书已存在: " + b.getId());
            }
        }
        // BOO-11/BOO-21 双判：扩展名声明 vs 字节内容嗅探——二进制族不符 422
        // （电子书文本族 txt/html/md 宽容；音频族两侧严格、无宽容面）。
        // 顺序纪律：dedup 409 在前（幂等优先，既有语义不破），嗅探在存储写入前（坏内容不落库）。
        String sniffed = audio ? BookAudioFormats.sniff(body) : BookFormats.sniff(body);
        boolean consistent = audio
                ? BookAudioFormats.consistent(format, sniffed)
                : BookFormats.consistent(format, sniffed);
        if (!consistent) {
            throw new ApiException(ErrorCode.VALIDATION,
                    "文件内容与声明格式不符: format=" + format + "，实测=" + sniffed);
        }
        c.storage().put(key, body,
                audio ? BookAudioFormats.contentTypeFor(format) : BookFormats.contentTypeFor(format));

        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor(author);
        b.setFormat(format);
        b.setObjectKey(key);
        b.setFileSize((long) body.length);
        b.setCreatedAt(LocalDateTime.now());
        mapper.insert(b);
        e.response().json(200, b);
    }

    // ---------- 书架与检索（BK-2） ----------

    private static void shelf(HttpExchange e, Ctx c) {
        String userId = BookGuard.userIdOf(e, c.auth());
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 50), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        String query = q.get("q");
        // V2（第 188 轮）：分类筛选——按 category_id 聚合该分类及其子孙 id 集合（空=不筛）。
        List<String> catIds = collectCategorySubtree(c, q.get("category_id"));
        // 第240轮·§3 空间密码：按分类筛选且该分类已加锁 → 未带有效令牌则 423
        requireCategoryUnlocked(c, e, q.get("category_id"));
        String facetNode = q.get("node");
        List<Book> items = c.data().mapper(BookMapper.class).searchVisible(
                userId, query == null || query.isBlank() ? null : query.trim(), catIds, facetNode, limit, offset);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    private static void getBook(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book b = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (b == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        e.response().json(200, b);
    }

    // ---------- 阅读直链（BK-3） ----------

    private static void read(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book b = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (b == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        var presigned = c.storage().presign(b.getObjectKey());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("bookId", b.getId());
        out.put("format", b.getFormat());
        out.put("url", presigned.url().toString());
        out.put("expiresInSeconds", c.cfg().s3PresignTtl());
        e.response().json(200, out);
    }

    /**
     * 阅读内容服务端转发（2026-12-15 功能点复盘批）：dev01 实测 RustFS 对 presign 直链不回 CORS 头，
     * 网页 epub.js 的 XHR 跨源被浏览器拦截（audio/img/iframe 类标签不受限，故其余域无感）。
     * 本端点同源回源 S3，归属校验与 /read 完全一致（findByIdVisible）；/read 保留给原生客户端直链下载。
     */
    private static void content(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book b = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (b == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        byte[] body;
        try {
            body = c.storage().get(b.getObjectKey());
        } catch (RuntimeException failure) {
            throw new ApiException(ErrorCode.INTERNAL, "书本内容读取失败: " + failure.getMessage());
        }
        String format = b.getFormat() == null ? "" : b.getFormat().toLowerCase(Locale.ROOT);
        // BOO-11/BOO-21：内容类型 = 电子书白名单（BookFormats 六格式）∪ 有声书白名单（BookAudioFormats mp3/m4a/m4b）；
        // 白名单外兜底 octet-stream
        String contentType = BookAudioFormats.isAudio(format)
                ? BookAudioFormats.contentTypeFor(format)
                : BookFormats.contentTypeFor(format);
        e.response().raw(200, contentType, body);
    }

    // ---------- 阅读进度（BK-4）：读写前先验证书本归属（SEC-04，防对任意 bookId 写进度） ----------

    private static void getProgress(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        if (c.data().mapper(BookMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        ReadingProgress p = c.data().mapper(ProgressMapper.class).find(userId, id);
        e.response().json(200, p == null ? Map.of("bookId", id, "position", "", "percent", 0) : p);
    }

    private static void saveProgress(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        if (c.data().mapper(BookMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        JsonNode node = jsonBody(e);
        String position = node.path("position").asText(null);
        Integer percent = node.path("percent").isNumber() ? node.path("percent").asInt() : null;
        if (percent != null && (percent < 0 || percent > 100)) {
            throw new ApiException(ErrorCode.VALIDATION, "percent 必须在 0~100: " + percent);
        }
        ProgressMapper mapper = c.data().mapper(ProgressMapper.class);
        if (mapper.find(userId, id) == null) {
            ReadingProgress p = new ReadingProgress();
            p.setId(UUID.randomUUID().toString());
            p.setUserId(userId);
            p.setBookId(id);
            p.setPosition(position);
            p.setPercent(percent);
            p.setUpdatedAt(LocalDateTime.now());
            mapper.insert(p);
        } else {
            mapper.update(userId, id, position, percent);
        }
        e.response().json(200, Map.of("bookId", id, "saved", true));
    }

    // ---------- 工具 ----------

    private static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空");
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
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

    /** 第240轮：分类已加锁且未带有效解锁令牌 → 423 Locked。 */
    private static void requireCategoryUnlocked(Ctx c, HttpExchange e, String categoryId) {
        if (categoryId == null || categoryId.isBlank()) {
            return;
        }
        com.bb_docs.hermitix.book.model.BookCategory cat =
                c.data().mapper(com.bb_docs.hermitix.book.mapper.BookCategoryMapper.class).findById(categoryId.trim());
        if (cat == null || !cat.isPasswordEnabled()) {
            return;
        }
        String token = e.request().header("X-Space-Unlock");
        if (!com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.valid(
                "book:category:" + cat.getId(), token)) {
            throw new ApiException(ErrorCode.LOCKED, "分类已加锁，请先解锁");
        }
    }
}
