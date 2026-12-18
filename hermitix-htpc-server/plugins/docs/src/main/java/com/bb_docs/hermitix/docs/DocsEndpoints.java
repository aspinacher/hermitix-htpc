package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.mapper.DocTagMapper;
import com.bb_docs.hermitix.docs.mapper.TagMapper;
import com.bb_docs.hermitix.docs.model.DocTag;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import com.bb_docs.hermitix.server.api.http.Names;

/** docs 端点装配（M5，docs/05 DC-1~3）：宿主统一信封（json() 只写 data）。 */
final class DocsEndpoints {

    record Ctx(DataAccess data, DocsConfig cfg, DocsStorage storage, AuthService auth, boolean mysqlFulltext,
               com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles,
               /** COM-05 B3：事件总线（可空=测试/无事件场景）；回收站软删/清理发 TrashCreated/PurgeCompleted。 */
               com.bb_docs.hermitix.server.api.event.EventBus events) {
    }

    private DocsEndpoints() {
    }

    private static final ObjectMapper JSON = new ObjectMapper();

    static void register(Router router, Ctx c) {
        Middleware guard = DocsGuard.guard(c.auth());

        router.post("/api/docs/upload", guard, e -> upload(e, c));
        router.get("/api/docs", guard, e -> search(e, c));
        router.get("/api/docs/tags", guard, e -> tags(e, c));
        // V3（第 184 轮）：多级标签树 CRUD——静态段必须先于 /api/docs/{id} 注册。
        router.get("/api/docs/tags/tree", guard, e -> tagTree(e, c));
        router.post("/api/docs/tags/tree", guard, e -> createTag(e, c));

        // 第240轮·§3 空间密码（文档标签）
        router.put("/api/docs/tags/tree/{id}/password", guard, e -> setTagPassword(e, c));
        router.delete("/api/docs/tags/tree/{id}/password", guard, e -> clearTagPassword(e, c));
        router.get("/api/docs/tags/tree/{id}/password", guard, e -> tagPasswordState(e, c));
        router.post("/api/docs/tags/tree/{id}/unlock", guard, e -> unlockTag(e, c));
        router.put("/api/docs/tags/tree/{id}", guard, e -> updateTag(e, c));
        router.delete("/api/docs/tags/tree/{id}", guard, e -> deleteTag(e, c));
        // 块式文档（docs/10 V-D1，BD-1）：静态段路由必须先于 /api/docs/{id} 注册（RouterImpl 按注册顺序首个命中）
        router.post("/api/docs/block", guard, e -> createBlockDoc(e, c));
        router.get("/api/docs/block", guard, e -> listBlockDocs(e, c));
        router.get("/api/docs/block/{id}", guard, e -> getBlockDoc(e, c));
        // V-D1：块式编辑器 Web 页（静态资源；编辑器页面用 Bearer Token 本地凭据调 API）
        router.get("/docs-editor", e -> editorIndex(e, c));
        router.get("/docs-editor/", e -> editorIndex(e, c));
        router.get("/docs-editor/assets/{file}", e -> editorAsset(e, c));
        router.get("/docs-editor/{path}", e -> editorAsset(e, c));
        router.put("/api/docs/block/{id}", guard, e -> updateBlockDoc(e, c));
        // 第265轮 OFF P1 批：批注（OFF-14）/单元格编辑（OFF-16）/回收站（OFF-25）——
        // 静态段 annotation/trash 与 block 子路径必须先于 /api/docs/{id} 注册（RouterImpl first-match-wins）。
        DocsAnnotationEndpoints.register(router, c);
        DocsCellEndpoints.register(router, c);
        DocsTrashEndpoints.register(router, c);
        // 第252轮：删除文档（审核暴露的缺口；OFF-25 起=软删进回收站）
        router.delete("/api/docs/{id}", guard, e -> deleteDoc(e, c));
        router.delete("/api/docs/block/{id}", guard, e -> deleteBlockDoc(e, c));
        router.get("/api/docs/{id}", guard, e -> getDoc(e, c));
        router.get("/api/docs/{id}/preview", guard, e -> preview(e, c));
        router.get("/api/docs/{id}/content", guard, e -> content(e, c));
    }

    // ---------- 上传入库（DC-1，raw body + query 元数据 + tags 逗号分隔） ----------

    private static void upload(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        String title = q.get("title");
        requireNonBlank(title, "title");
        if (title.length() > 255) {
            throw new ApiException(ErrorCode.VALIDATION, "标题过长（最大 255 字符，数据库列宽）");
        }
        String format = normalizeFormat(q.get("format"));
        requireNonBlank(format, "format（pdf/md）");
        byte[] body = e.request().body();
        if (body == null || body.length == 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 octet-stream 文档内容）");
        }
        if (body.length > c.cfg().uploadMaxBytes()) {
            throw new ApiException(ErrorCode.VALIDATION, "文件超过上传上限（" + c.cfg().uploadMaxBytes() + " 字节）");
        }
        String userId = DocsGuard.userIdOf(e, c.auth());
        String key = c.cfg().docsPrefix() + userId + "/" + UUID.randomUUID() + "." + format;

        String contentText = null;
        if ("md".equals(format)) {
            contentText = new String(body, StandardCharsets.UTF_8);
        }
        c.storage().put(key, body, "pdf".equals(format) ? "application/pdf" : "text/markdown; charset=utf-8");

        DocItem d = new DocItem();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setFormat(format);
        d.setObjectKey(key);
        d.setFileSize((long) body.length);
        d.setContentText(contentText);
        d.setCreatedAt(LocalDateTime.now());
        c.data().mapper(DocMapper.class).insert(d);

        DocMapper mapper = c.data().mapper(DocMapper.class);
        String tags = q.get("tags");
        if (tags != null && !tags.isBlank()) {
            for (String raw : tags.split(",")) {
                String tag = raw.trim();
                if (!tag.isEmpty()) {
                    // 自审：标签列宽（VARCHAR(64)；H2 测不出 MySQL 截断——超长曾 500）
                    if (tag.length() > 64) {
                        throw new ApiException(ErrorCode.VALIDATION, "标签过长（最大 64 字符）: " + tag);
                    }
                    mapper.insertTag(UUID.randomUUID().toString(), d.getId(), tag);
                }
            }
        }
        e.response().json(200, withTags(mapper.findById(d.getId())));
    }

    // ---------- 检索（DC-2：标题/内容/标签；SEC docs 收口批·缺口1：按请求者作用域） ----------

    private static void search(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 50), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        String query = q.get("q");
        String tag = q.get("tag");
        // 第240轮·§3 空间密码：按标签筛选且该标签已加锁 → 未带有效令牌则 423
        requireTagUnlocked(c, e, tag);
        DocMapper mapper = c.data().mapper(DocMapper.class);
        // 自审：fulltext 查询内的 LIKE 子句需转义值（MATCH 用原值——两套语义，轮 234）
        String qLike = query == null || query.isBlank()
                ? null
                : query.trim().replace("#", "##").replace("%", "#%").replace("_", "#_");
        // SEC docs 收口批（缺口1）：检索按请求者作用域——此前无 user_id 过滤，多用户交叉可见
        String userId = DocsGuard.userIdOf(e, c.auth());
        String tagFilter = tag == null || tag.isBlank() ? null : tag.trim();
        String qExact = query == null || query.isBlank() ? null : query.trim();
        // 第298轮·seed-3y D1 修复：LIKE 优先 + MATCH 回落。
        // dev01 600 篇实证（2026-12-18，.localdata/docs-d1-fix/ 探针）：ngram MATCH boolean 噪声
        // 命中 601/602 篇——q=SEED-Doc-07（在体标题）limit=500 时 ORDER BY created_at DESC LIMIT
        // 把精确项截断（pos=-1）；q=Modest 混入不相关 "The Art of War"。
        // 故精确子串检索恒走 LIKE 段（searchVisible——与 H2 同构、零噪声），ngram 全文仅在
        // 无精确命中时回落（保留 EN-1 模糊检索）；空 q 直接走列表（两段无 q 语义相同，行为不变）。
        List<DocItem> items = mapper.searchVisible(userId, qLike, tagFilter, limit, offset);
        if (c.mysqlFulltext() && qExact != null && items.isEmpty()) {
            items = mapper.searchFulltextVisible(userId, qExact, qLike, tagFilter, limit, offset);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    private static void tags(HttpExchange e, Ctx c) {
        e.response().json(200, c.data().mapper(TagMapper.class).allTags());
    }

    // ---------- V3 多级标签树（第 184 轮·IA 各域多级分类 docs 域）----------

    private static void tagTree(HttpExchange e, Ctx c) {
        e.response().json(200, DocsTagTree.buildTree(c.data().mapper(DocTagMapper.class).findAll()));
    }

    private static void createTag(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJsonBody(e);
        String name = stringOf(body.get("name"));
        if (name == null || name.isEmpty()) {
            throw new ApiException(ErrorCode.VALIDATION, "标签名不能为空");
        }
        Names.requireSafe(name, "标签名");
        if (name.length() > 64) {
            throw new ApiException(ErrorCode.VALIDATION, "标签名过长（最大 64 字符，数据库列宽）");
        }
        Names.requireSafe(name, "标签名");
        String parentId = stringOf(body.get("parentId"));
        DocTagMapper tm = c.data().mapper(DocTagMapper.class);
        if (parentId != null && !parentId.isEmpty()) {
            DocTag parent = tm.findById(parentId);
            if (parent == null) {
                throw new ApiException(ErrorCode.VALIDATION, "父标签不存在: " + parentId);
            }
        }
        // 第235轮·批H：标签可选绑定对象存储与路径
        String profileId = stringOf(body.get("storageProfileId"));
        String prefix = stringOf(body.get("storagePrefix"));
        validateStorageBinding(c, profileId, prefix, "标签");
        DocTag t = new DocTag();
        t.setId(UUID.randomUUID().toString());
        t.setUserId(DocsGuard.userIdOf(e, c.auth()));
        t.setName(name);
        t.setParentId(parentId == null || parentId.isEmpty() ? null : parentId);
        t.setCreatedAt(LocalDateTime.now());
        t.setStorageProfileId(profileId);
        t.setStoragePrefix(prefix);
        tm.insert(t);
        e.response().json(201, t);
    }

    /** 第240轮·§3 空间密码：设/改标签口令（仅属主）。 */
    private static void setTagPassword(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.docs.model.DocTag tag = ownedTag(e, c);
        String raw = pwOf(readJsonBody(e));
        requirePwStrength(raw);
        c.data().mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class)
                .setPassword(tag.getId(), com.bb_docs.hermitix.server.api.security.Passwords.hash(raw));
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("docs:tag:" + tag.getId());
        e.response().json(200, Map.of("id", tag.getId(), "hasPassword", true));
    }

    /** 第240轮：取消标签口令（仅属主）。 */
    private static void clearTagPassword(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.docs.model.DocTag tag = ownedTag(e, c);
        c.data().mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).clearPassword(tag.getId());
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("docs:tag:" + tag.getId());
        e.response().json(200, Map.of("id", tag.getId(), "hasPassword", false));
    }

    /** 第240轮：查询是否加锁（只回布尔）。 */
    private static void tagPasswordState(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.docs.model.DocTag tag = ownedTag(e, c);
        e.response().json(200, Map.of("id", tag.getId(), "hasPassword", tag.isPasswordEnabled()));
    }

    /** 第240轮：解锁 → 签发短期令牌（8h）；错口令 423。 */
    private static void unlockTag(HttpExchange e, Ctx c) {
        com.bb_docs.hermitix.docs.model.DocTag tag = ownedTag(e, c);
        if (!tag.isPasswordEnabled()) {
            e.response().json(200, Map.of("locked", false));
            return;
        }
        String raw = pwOf(readJsonBody(e));
        if (raw == null || !com.bb_docs.hermitix.server.api.security.Passwords.verify(raw, tag.getPasswordHash())) {
            throw new ApiException(ErrorCode.LOCKED, "口令不正确");
        }
        String token = com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.issue("docs:tag:" + tag.getId());
        e.response().json(200, Map.of("locked", false, "token", token,
                "expiresInSeconds", com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.TTL_SECONDS));
    }

    /** 第240轮：属主校验（非属主/不存在一律 404）。 */
    private static com.bb_docs.hermitix.docs.model.DocTag ownedTag(HttpExchange e, Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        if (id == null || id.isBlank()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在或无权操作");
        }
        com.bb_docs.hermitix.docs.model.DocTag tag =
                c.data().mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).findById(id);
        if (tag == null || !userId.equals(tag.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在或无权操作");
        }
        return tag;
    }

    /** 第240轮：口令强度 6..128。 */
    private static void requirePwStrength(String raw) {
        try {
            com.bb_docs.hermitix.server.api.security.Passwords.requireStrength(raw);
        } catch (IllegalArgumentException bad) {
            throw new ApiException(ErrorCode.VALIDATION, bad.getMessage());
        }
    }

    /** 第240轮：取 JSON 体的 password 字段（docs 的 readJsonBody 返回 Map）。 */
    private static String pwOf(Map<String, Object> body) {
        if (body == null) {
            return null;
        }
        Object v = body.get("password");
        return v instanceof String s && !((String) v).isEmpty() ? (String) v : null;
    }

    /** 第240轮：标签已加锁且未带有效解锁令牌 → 423 Locked。 */
    private static void requireTagUnlocked(Ctx c, HttpExchange e, String tagId) {
        if (tagId == null || tagId.isBlank()) {
            return;
        }
        com.bb_docs.hermitix.docs.model.DocTag tag =
                c.data().mapper(com.bb_docs.hermitix.docs.mapper.DocTagMapper.class).findById(tagId.trim());
        if (tag == null || !tag.isPasswordEnabled()) {
            return;
        }
        String token = e.request().header("X-Space-Unlock");
        if (!com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.valid("docs:tag:" + tag.getId(), token)) {
            throw new ApiException(ErrorCode.LOCKED, "标签已加锁，请先解锁");
        }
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

    private static void updateTag(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "tag id");
        DocTagMapper tm = c.data().mapper(DocTagMapper.class);
        DocTag cur = tm.findById(id);
        // SEC docs 收口批（域内审计·新缺口）：标签写=属主——非属主/不存在一律 404（对齐 ownedTag 口径）
        if (cur == null || !DocsGuard.userIdOf(e, c.auth()).equals(cur.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在或无权操作: " + id);
        }
        Map<String, Object> body = readJsonBody(e);
        String name = stringOf(body.get("name"));
        if (name != null && !name.isEmpty()) {
            if (name.length() > 64) {
                throw new ApiException(ErrorCode.VALIDATION, "标签名过长（最大 64 字符，数据库列宽）");
            }
            Names.requireSafe(name, "标签名");
            cur.setName(name);
        }
        String parentId = stringOf(body.get("parentId"));
        if (parentId != null) {
            // 防环：目标节点不得是自身或自身后代（上溯自身链判重，64 步上限）
            String probe = parentId.isEmpty() ? null : parentId;
            String cursor = probe;
            int steps = 0;
            while (cursor != null && steps < 64) {
                if (cursor.equals(id)) {
                    throw new ApiException(ErrorCode.VALIDATION, "父标签不能是自身或其子孙（防环）");
                }
                DocTag up = tm.findById(cursor);
                cursor = up == null ? null : up.getParentId();
                steps++;
            }
            cur.setParentId(probe);
        }
        tm.update(cur);
        e.response().json(200, cur);
    }

    private static void deleteTag(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "tag id");
        DocTagMapper tm = c.data().mapper(DocTagMapper.class);
        DocTag cur = tm.findById(id);
        // SEC docs 收口批（域内审计·新缺口）：标签写=属主——非属主/不存在一律 404（对齐 ownedTag 口径）
        if (cur == null || !DocsGuard.userIdOf(e, c.auth()).equals(cur.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在或无权操作: " + id);
        }
        if (tm.countChildren(id) > 0) {
            throw new ApiException(ErrorCode.VALIDATION, "该标签下有子标签，请先删除或移动子标签");
        }
        int rows = tm.deleteById(id);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("deleted", id);
        out.put("rows", rows);
        e.response().json(200, out);
    }



    private static void getDoc(HttpExchange e, Ctx c) {
        DocItem d = requireActiveDoc(e, c);
        e.response().json(200, withTags(d));
    }

    /** OFF-25：回收站内文档浏览面不可见（不可见=不存在）。
     *  SEC docs 收口批（缺口2）：详情/preview/content 统一按请求者作用域——findByIdVisible
     *  （非属主=不可见=404，对齐 book SEC-04 口径；单用户场景行为零变化）。 */
    private static DocItem requireActiveDoc(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "doc id");
        String userId = DocsGuard.userIdOf(e, c.auth());
        DocItem d = c.data().mapper(DocMapper.class).findByIdVisible(id, userId);
        if (d == null || d.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "文档不存在: " + id);
        }
        return d;
    }

    // ---------- 在线预览（DC-3）：预签名直链（PDF iframe/MD 前端 fetch 渲染） ----------

    private static void preview(HttpExchange e, Ctx c) {
        DocItem d = requireActiveDoc(e, c);
        var presigned = c.storage().presign(d.getObjectKey());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("docId", d.getId());
        out.put("format", d.getFormat());
        out.put("url", presigned.url().toString());
        out.put("expiresInSeconds", c.cfg().s3PresignTtl());
        e.response().json(200, out);
    }

    /** MD 正文（前端 marked.js 渲染）；PDF 走 preview 直链 */
    private static void content(HttpExchange e, Ctx c) {
        DocItem d = requireActiveDoc(e, c);
        if (!"md".equals(d.getFormat())) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "仅 MD 文档提供 content（PDF 请用 preview）");
        }
        e.response().json(200, Map.of("docId", d.getId(), "title", d.getTitle(), "text", d.getContentText() == null ? "" : d.getContentText()));
    }


    // ---------- 块式文档（docs/10 V-D1 服务端半，BD-1）：blocks JSON 存取 + 乐观锁 ----------

    private static void createBlockDoc(HttpExchange e, Ctx c) {
        Map<String, Object> body = readJsonBody(e);
        String title = stringOf(body.get("title"));
        requireNonBlank(title, "title");
        if (title.length() > 255) {
            throw new ApiException(ErrorCode.VALIDATION, "标题过长（最大 255 字符，数据库列宽）");
        }
        requireBlocks(body);
        String userId = DocsGuard.userIdOf(e, c.auth());
        BlockDoc d = new BlockDoc();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setBlocksJson(writeJson(body.get("blocks")));
        d.setContentText(extractText(body.get("blocks")));
        d.setCreatedAt(LocalDateTime.now());
        d.setUpdatedAt(d.getCreatedAt());
        d.setVersion(1L);
        c.data().mapper(BlockDocMapper.class).insert(d);
        e.response().json(200, blockApi(d, true));
    }

    private static void listBlockDocs(HttpExchange e, Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        // 自审：q 过滤（编辑器搜索框，轮 232——此前文档一多只能滚动翻）
        String q = e.request().queryParams().get("q");
        // 自审：LIKE 通配符转义（轮 233——q=% 曾匹配全部文档；与 vision 轮 192 同款）
        String kw = (q == null || q.isBlank())
                ? null
                : q.trim().replace("#", "##").replace("%", "#%").replace("_", "#_");
        List<Map<String, Object>> items = new ArrayList<>();
        for (BlockDoc d : c.data().mapper(BlockDocMapper.class).searchByUser(userId, kw)) {
            items.add(blockApi(d, false));
        }
        e.response().json(200, Map.of("items", items));
    }

    private static void getBlockDoc(HttpExchange e, Ctx c) {
        e.response().json(200, blockApi(requireBlockDoc(e, c), true));
    }

    private static void updateBlockDoc(HttpExchange e, Ctx c) {
        BlockDocMapper mapper = c.data().mapper(BlockDocMapper.class);
        BlockDoc existing = requireBlockDoc(e, c);
        Map<String, Object> body = readJsonBody(e);
        Long version = longOf(body.get("version"));
        if (version == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 version（乐观锁）");
        }
        String title = body.get("title") == null ? existing.getTitle() : stringOf(body.get("title"));
        requireNonBlank(title, "title");
        if (title.length() > 255) {
            throw new ApiException(ErrorCode.VALIDATION, "标题过长（最大 255 字符，数据库列宽）");
        }
        Object blocks = body.get("blocks") != null ? body.get("blocks") : parseBlocks(existing.getBlocksJson());
        BlockDoc d = new BlockDoc();
        d.setId(existing.getId());
        d.setUserId(existing.getUserId());
        d.setTitle(title);
        d.setBlocksJson(writeJson(blocks));
        d.setContentText(extractText(blocks));
        d.setUpdatedAt(LocalDateTime.now());
        d.setVersion(version);
        int rows = mapper.update(d);
        if (rows == 0) {
            throw new ApiException(ErrorCode.CONFLICT, "版本冲突（提交 version=" + version + "，服务端已更新），请刷新后重试");
        }
        e.response().json(200, blockApi(mapper.findById(existing.getId()), true));
    }

    /** 第252轮·审核暴露的缺口：删除文档。OFF-25 行为变更：硬删 → 软删进回收站（保留期内可还原；
     *  标签不再即时解绑——还原回原位的前提；彻底删在回收站路径）。属主校验不变（禁删他人文档）。 */
    private static void deleteDoc(HttpExchange e, Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "doc id");
        DocItem doc = c.data().mapper(DocMapper.class).findById(id);
        if (doc == null || doc.getUserId() == null || !doc.getUserId().equals(userId)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "文档不存在: " + id);
        }
        // COM-05 B3：软删经 (id, actor) 重载发 TrashCreated（G5 起点；幂等=仅首次软删发）
        e.response().json(200, com.bb_docs.hermitix.docs.service.DocsTrashService.of(c.data(), c.storage(), c.cfg(), c.events()).trashDoc(id, userId));
    }

    /** OFF-25 行为变更：硬删 → 软删进回收站；并补属主校验（此前 requireBlockDoc 不查属主——
     *  知 id 即可删他人块文档的越权面，与 deleteDoc 属主口径对齐；行为变更已列清单回报）。 */
    private static void deleteBlockDoc(HttpExchange e, Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "doc id");
        BlockDoc d = c.data().mapper(BlockDocMapper.class).findById(id);
        if (d == null || d.getUserId() == null || !d.getUserId().equals(userId)) {
            throw new ApiException(ErrorCode.NOT_FOUND, "块式文档不存在: " + id);
        }
        // COM-05 B3：块文档软删同口径（id, actor）重载
        e.response().json(200, com.bb_docs.hermitix.docs.service.DocsTrashService.of(c.data(), c.storage(), c.cfg(), c.events()).trashBlock(id, userId));
    }

    /** SEC docs 收口批（缺口3）：块文档 GET/PUT 按请求者作用域——此前 requireBlockDoc 不查属主，
     *  知 id 即可读/改他人块文档（delete 路径 off-p1 批已封）；对齐 deleteBlockDoc/DocsCellEndpoints 属主口径。 */
    private static BlockDoc requireBlockDoc(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "doc id");
        String userId = DocsGuard.userIdOf(e, c.auth());
        BlockDoc d = c.data().mapper(BlockDocMapper.class).findByIdVisible(id, userId);
        if (d == null || d.getDeletedAt() != null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "块式文档不存在: " + id);
        }
        return d;
    }

    // ---------- 块式文档工具 ----------

    /** 递归遍历 blocks JSON 拼接所有字符串值为纯文本（跳过 id/type/textColor/backgroundColor 元数据键），供全文检索。 */
    static String extractText(Object node) {
        StringBuilder sb = new StringBuilder();
        collectText(node, sb);
        String text = sb.toString().trim();
        return text.isEmpty() ? null : text;
    }

    private static void collectText(Object node, StringBuilder sb) {
        if (node instanceof Map<?, ?> map) {
            for (Map.Entry<?, ?> en : map.entrySet()) {
                String key = String.valueOf(en.getKey());
                if ("id".equals(key) || "type".equals(key) || "textColor".equals(key) || "backgroundColor".equals(key)) {
                    continue;
                }
                collectText(en.getValue(), sb);
            }
        } else if (node instanceof List<?> list) {
            for (Object item : list) {
                collectText(item, sb);
            }
        } else if (node instanceof String s) {
            if (!s.isBlank()) {
                if (sb.length() > 0) {
                    sb.append('\n');
                }
                sb.append(s.trim());
            }
        }
    }

    private static Map<String, Object> blockApi(BlockDoc d, boolean withBlocks) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", d.getId());
        out.put("userId", d.getUserId());
        out.put("title", d.getTitle());
        if (withBlocks) {
            out.put("blocks", parseBlocks(d.getBlocksJson()));
        }
        out.put("contentText", d.getContentText());
        out.put("version", d.getVersion());
        out.put("createdAt", d.getCreatedAt());
        out.put("updatedAt", d.getUpdatedAt());
        return out;
    }

    private static Object parseBlocks(String blocksJson) {
        try {
            return JSON.readValue(blocksJson, Object.class);
        } catch (Exception failure) {
            return List.of();
        }
    }

    private static Map<String, Object> readJsonBody(HttpExchange e) {
        byte[] raw = e.request().body();
        if (raw == null || raw.length == 0) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空（需 JSON）");
        }
        try {
            return JSON.readValue(raw, new com.fasterxml.jackson.core.type.TypeReference<Map<String, Object>>() { });
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体 JSON 解析失败: " + failure.getMessage());
        }
    }

    private static String writeJson(Object value) {
        try {
            return JSON.writeValueAsString(value);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.INTERNAL, "blocks JSON 序列化失败: " + failure.getMessage());
        }
    }

    private static void requireBlocks(Map<String, Object> body) {
        if (body.get("blocks") == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 blocks");
        }
    }

    private static String stringOf(Object v) {
        return v == null ? null : String.valueOf(v);
    }

    private static Long longOf(Object v) {
        if (v == null) {
            return null;
        }
        if (v instanceof Number n) {
            return n.longValue();
        }
        try {
            return Long.parseLong(String.valueOf(v).trim());
        } catch (NumberFormatException nfe) {
            return null;
        }
    }

    // ---------- 工具 ----------

    private static Object withTags(DocItem d) {
        if (d == null) {
            return Map.of();
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", d.getId());
        out.put("title", d.getTitle());
        out.put("format", d.getFormat());
        out.put("fileSize", d.getFileSize());
        out.put("tags", d.getTags() == null || d.getTags().isEmpty() ? List.of() : List.of(d.getTags().split(",")));
        out.put("createdAt", d.getCreatedAt());
        return out;
    }

    private static String normalizeFormat(String v) {
        if (v == null) {
            return null;
        }
        String s = v.trim().toLowerCase(java.util.Locale.ROOT);
        return ("pdf".equals(s) || "md".equals(s)) ? s : null;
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

    /** V-D1：编辑器首页（classpath /web/index.html）。 */
    private static void editorIndex(HttpExchange e, Ctx c) {
        byte[] html = DocsEditorResources.index();
        if (html == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "编辑器资源未构建");
        }
        e.response().raw(200, "text/html; charset=utf-8", html);
    }

    /** V-D1：编辑器静态资产（assets/*；未命中回退 index.html 以支持 SPA）。 */
    private static void editorAsset(HttpExchange e, Ctx c) {
        String path = "assets/" + e.request().pathVar("file");
        byte[] body = DocsEditorResources.asset(path);
        if (body == null) {
            byte[] html = DocsEditorResources.index();
            if (html == null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "资源不存在");
            }
            e.response().raw(200, "text/html; charset=utf-8", html);
            return;
        }
        String ctype = path.endsWith(".js") ? "text/javascript" : path.endsWith(".css") ? "text/css"
                : path.endsWith(".svg") ? "image/svg+xml" : path.endsWith(".woff2") ? "font/woff2" : "application/octet-stream";
        e.response().raw(200, ctype, body);
    }
}
