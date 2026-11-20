package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.mapper.TagMapper;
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

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/** docs 端点装配（M5，docs/05 DC-1~3）：宿主统一信封（json() 只写 data）。 */
final class DocsEndpoints {

    record Ctx(DataAccess data, DocsConfig cfg, DocsStorage storage, AuthService auth, boolean mysqlFulltext) {
    }

    private DocsEndpoints() {
    }

    static void register(Router router, Ctx c) {
        Middleware guard = DocsGuard.guard(c.auth());

        router.post("/api/docs/upload", guard, e -> upload(e, c));
        router.get("/api/docs", guard, e -> search(e, c));
        router.get("/api/docs/tags", guard, e -> tags(e, c));
        router.get("/api/docs/{id}", guard, e -> getDoc(e, c));
        router.get("/api/docs/{id}/preview", guard, e -> preview(e, c));
        router.get("/api/docs/{id}/content", guard, e -> content(e, c));
    }

    // ---------- 上传入库（DC-1，raw body + query 元数据 + tags 逗号分隔） ----------

    private static void upload(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        String title = q.get("title");
        requireNonBlank(title, "title");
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
                    mapper.insertTag(UUID.randomUUID().toString(), d.getId(), tag);
                }
            }
        }
        e.response().json(200, withTags(mapper.findById(d.getId())));
    }

    // ---------- 检索（DC-2：标题/内容/标签） ----------

    private static void search(HttpExchange e, Ctx c) {
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 50), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        String query = q.get("q");
        String tag = q.get("tag");
        DocMapper mapper = c.data().mapper(DocMapper.class);
        List<DocItem> items = c.mysqlFulltext()
                ? mapper.searchFulltext(
                        query == null || query.isBlank() ? null : query.trim(),
                        tag == null || tag.isBlank() ? null : tag.trim(),
                        limit, offset)
                : mapper.search(
                        query == null || query.isBlank() ? null : query.trim(),
                        tag == null || tag.isBlank() ? null : tag.trim(),
                        limit, offset);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    private static void tags(HttpExchange e, Ctx c) {
        e.response().json(200, c.data().mapper(TagMapper.class).allTags());
    }

    private static void getDoc(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "doc id");
        DocItem d = c.data().mapper(DocMapper.class).findById(id);
        if (d == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "文档不存在: " + id);
        }
        e.response().json(200, withTags(d));
    }

    // ---------- 在线预览（DC-3）：预签名直链（PDF iframe/MD 前端 fetch 渲染） ----------

    private static void preview(HttpExchange e, Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "doc id");
        DocItem d = c.data().mapper(DocMapper.class).findById(id);
        if (d == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "文档不存在: " + id);
        }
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
        String id = e.request().pathVar("id");
        requireNonBlank(id, "doc id");
        DocItem d = c.data().mapper(DocMapper.class).findById(id);
        if (d == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "文档不存在: " + id);
        }
        if (!"md".equals(d.getFormat())) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "仅 MD 文档提供 content（PDF 请用 preview）");
        }
        e.response().json(200, Map.of("docId", d.getId(), "title", d.getTitle(), "text", d.getContentText() == null ? "" : d.getContentText()));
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
}
