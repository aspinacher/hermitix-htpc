package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.BlockDocMapper;
import com.bb_docs.hermitix.docs.mapper.DocAnnotationMapper;
import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocAnnotation;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.time.ZoneOffset;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * 批注路由（OFF-14，架构卷3 §O5.4 契约草案落地；DocsEndpoints 已较大——本类承载全部新逻辑，
 * 由 DocsEndpoints.register 装配；认证沿用 DocsGuard（Bearer/token），权限口径=属主（不可见=不存在）。
 *
 * <p>契约四路由：POST /api/docs/annotation（同步创建，重复锚 422）；GET /api/docs/annotation
 * ?doc_id=&block_doc_id=&cursor=&limit=（键集分页，v1 即带游标——吸取 T-OFFICE-04 教训）；
 * PUT /api/docs/annotation/{id}（LWW，不用 409 版本锁，rev 单调）；DELETE /api/docs/annotation/{id}
 * （软删 deleted_at + 到期物理清——到期清理由回收站统一路径执行，见 DocsTrashService.purgeExpired）。
 *
 * <p>设计裁决登记（与需求文档差异见回报）：目标恰一（docId XOR blockDocId，均校验属主且未删）；
 * anchorKind 闭集取卷3 草案 4 值 ∪ 卷2 客户端 5 值的并集（6 值）；anchor 必须为 JSON 对象，
 * 入库前规范串化（Jackson 读+写），重复检测按规范串精确比较；到期物理清不另设 purge_after 列，
 * 按 deleted_at+保留期（docs.trash.retention-days）计算。
 */
final class DocsAnnotationEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 锚类型闭集：卷3 §O5.4 草案（block/pdf_page/cfi/form_field）∪ 卷2 客户端（block/pdf_page/epub_cfi/range/form_field）。 */
    static final Set<String> ANCHOR_KINDS = Set.of("block", "pdf_page", "cfi", "epub_cfi", "range", "form_field");

    private static final int DEFAULT_LIMIT = 100;
    private static final int MAX_LIMIT = 500;
    private static final int COLOR_MAX = 16;

    private DocsAnnotationEndpoints() {
    }

    static void register(Router router, DocsEndpoints.Ctx c) {
        Middleware guard = DocsGuard.guard(c.auth());
        router.post("/api/docs/annotation", guard, e -> create(e, c));
        router.get("/api/docs/annotation", guard, e -> list(e, c));
        router.put("/api/docs/annotation/{id}", guard, e -> update(e, c));
        router.delete("/api/docs/annotation/{id}", guard, e -> delete(e, c));
    }

    // ---------- POST /api/docs/annotation ----------

    private static void create(HttpExchange e, DocsEndpoints.Ctx c) {
        Map<String, Object> body = readJsonBody(e);
        String userId = DocsGuard.userIdOf(e, c.auth());
        String docId = blankToNull(stringOf(body.get("docId")));
        String blockDocId = blankToNull(stringOf(body.get("blockDocId")));
        if (docId != null && blockDocId != null) {
            throw new ApiException(ErrorCode.VALIDATION, "docId 与 blockDocId 互斥（批注只挂一类目标）");
        }
        if (docId == null && blockDocId == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少目标文档（docId 或 blockDocId 恰一）");
        }
        requireTargetAlive(c, userId, docId, blockDocId);
        String anchorKind = stringOf(body.get("anchorKind"));
        if (anchorKind == null || anchorKind.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 anchorKind");
        }
        anchorKind = anchorKind.trim();
        if (!ANCHOR_KINDS.contains(anchorKind)) {
            throw new ApiException(ErrorCode.VALIDATION, "anchorKind 非法（闭集: " + String.join("/", ANCHOR_KINDS.stream().sorted().toList()) + "）");
        }
        Object anchorRaw = body.get("anchor");
        if (anchorRaw == null) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 anchor（锚点 JSON 对象）");
        }
        if (!(anchorRaw instanceof Map<?, ?>)) {
            throw new ApiException(ErrorCode.VALIDATION, "anchor 必须为 JSON 对象（块 ID+偏移等结构由客户端定义）");
        }
        String anchor = canonical(anchorRaw);
        DocAnnotationMapper am = c.data().mapper(DocAnnotationMapper.class);
        if (am.findExisting(userId, docId, blockDocId, anchorKind, anchor) != null) {
            throw new ApiException(ErrorCode.VALIDATION, "该锚点已有批注（同用户同目标同锚不重复创建）");
        }
        String color = blankToNull(stringOf(body.get("color")));
        if (color != null && color.length() > COLOR_MAX) {
            throw new ApiException(ErrorCode.VALIDATION, "color 过长（最大 " + COLOR_MAX + " 字符，数据库列宽）");
        }
        LocalDateTime now = LocalDateTime.now();
        DocAnnotation a = new DocAnnotation();
        a.setId(UUID.randomUUID().toString());
        a.setUserId(userId);
        a.setDocId(docId);
        a.setBlockDocId(blockDocId);
        a.setAnchorKind(anchorKind);
        a.setAnchor(anchor);
        a.setBody(body.get("body") == null ? null : stringOf(body.get("body")));
        a.setColor(color);
        a.setResolved(Boolean.FALSE);
        a.setCreatedAt(now);
        a.setUpdatedAt(now);
        a.setRev(1L);
        am.insert(a);
        e.response().json(200, dto(am.findById(a.getId()), true));
    }

    /** 目标存活校验：存在+属主+未删（回收站内文档不可挂新批注）；非属主/不存在/已删一律 404。 */
    private static void requireTargetAlive(DocsEndpoints.Ctx c, String userId, String docId, String blockDocId) {
        if (docId != null) {
            DocItem d = c.data().mapper(DocMapper.class).findById(docId);
            if (d == null || !userId.equals(d.getUserId()) || d.getDeletedAt() != null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "文档不存在: " + docId);
            }
        } else {
            BlockDoc b = c.data().mapper(BlockDocMapper.class).findById(blockDocId);
            if (b == null || !userId.equals(b.getUserId()) || b.getDeletedAt() != null) {
                throw new ApiException(ErrorCode.NOT_FOUND, "块式文档不存在: " + blockDocId);
            }
        }
    }

    // ---------- GET /api/docs/annotation ----------

    private static void list(HttpExchange e, DocsEndpoints.Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        Map<String, String> q = e.request().queryParams();
        // 草案参数名 doc_id（蛇形）为主，兼容驼峰 docId；block_doc_id 同理
        String docId = firstNonBlank(q.get("doc_id"), q.get("docId"));
        String blockDocId = firstNonBlank(q.get("block_doc_id"), q.get("blockDocId"));
        int limit = clamp(intOf(q.get("limit"), DEFAULT_LIMIT), 1, MAX_LIMIT);
        LocalDateTime cursorTs = null;
        String cursorId = null;
        String cursor = q.get("cursor");
        if (cursor != null && !cursor.isBlank()) {
            long micros;
            String id;
            try {
                String raw = new String(Base64.getUrlDecoder().decode(cursor.trim()), StandardCharsets.UTF_8);
                int split = raw.indexOf(':');
                if (split <= 0 || split == raw.length() - 1) {
                    throw new IllegalArgumentException("cursor 形状非法");
                }
                micros = Long.parseLong(raw.substring(0, split));
                id = raw.substring(split + 1);
            } catch (RuntimeException malformed) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "cursor 非法（须用上一页返回的 nextCursor 原样回传）");
            }
            cursorTs = LocalDateTime.ofEpochSecond(Math.floorDiv(micros, 1_000_000L),
                    (int) Math.floorMod(micros, 1_000_000L) * 1000, ZoneOffset.UTC);
            cursorId = id;
        }
        List<DocAnnotation> rows = c.data().mapper(DocAnnotationMapper.class)
                .listByUser(userId, docId, blockDocId, cursorTs, cursorId, limit);
        List<Map<String, Object>> items = new java.util.ArrayList<>();
        for (DocAnnotation a : rows) {
            items.add(dto(a, false));
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("nextCursor", rows.size() == limit && !rows.isEmpty() ? encodeCursor(rows.get(rows.size() - 1)) : null);
        out.put("limit", limit);
        e.response().json(200, out);
    }

    // ---------- PUT /api/docs/annotation/{id}（LWW） ----------

    private static void update(HttpExchange e, DocsEndpoints.Ctx c) {
        DocAnnotation a = requireOwnedAnnotation(e, c, false);
        Map<String, Object> body = readJsonBody(e);
        boolean touched = false;
        if (body.containsKey("anchor")) {
            Object anchorRaw = body.get("anchor");
            if (!(anchorRaw instanceof Map<?, ?>)) {
                throw new ApiException(ErrorCode.VALIDATION, "anchor 必须为 JSON 对象");
            }
            a.setAnchor(canonical(anchorRaw));
            touched = true;
        }
        if (body.containsKey("body")) {
            a.setBody(body.get("body") == null ? null : stringOf(body.get("body")));
            touched = true;
        }
        if (body.containsKey("color")) {
            String color = body.get("color") == null ? null : blankToNull(stringOf(body.get("color")));
            if (color != null && color.length() > COLOR_MAX) {
                throw new ApiException(ErrorCode.VALIDATION, "color 过长（最大 " + COLOR_MAX + " 字符，数据库列宽）");
            }
            a.setColor(color);
            touched = true;
        }
        if (body.containsKey("resolved")) {
            Object v = body.get("resolved");
            if (!(v instanceof Boolean)) {
                throw new ApiException(ErrorCode.VALIDATION, "resolved 必须为布尔");
            }
            a.setResolved((Boolean) v);
            touched = true;
        }
        if (!touched) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "无可更新字段（anchor/body/color/resolved 至少一）");
        }
        a.setUpdatedAt(LocalDateTime.now());
        int rows = c.data().mapper(DocAnnotationMapper.class).update(a);
        if (rows == 0) {
            throw new ApiException(ErrorCode.NOT_FOUND, "批注不存在或已删除: " + a.getId());
        }
        e.response().json(200, dto(c.data().mapper(DocAnnotationMapper.class).findById(a.getId()), true));
    }

    // ---------- DELETE /api/docs/annotation/{id}（软删+幂等） ----------

    private static void delete(HttpExchange e, DocsEndpoints.Ctx c) {
        DocAnnotation a = requireOwnedAnnotation(e, c, true);
        LocalDateTime deletedAt = a.getDeletedAt();
        if (deletedAt == null) {
            c.data().mapper(DocAnnotationMapper.class).softDelete(a.getId(), LocalDateTime.now());
            // 回读库值作权威时点（H2/MySQL TIMESTAMP 精度截断——幂等重复删返回同一时点）
            DocAnnotation fresh = c.data().mapper(DocAnnotationMapper.class).findById(a.getId());
            deletedAt = fresh == null || fresh.getDeletedAt() == null ? LocalDateTime.now() : fresh.getDeletedAt();
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", a.getId());
        out.put("deleted", true);
        out.put("deletedAt", deletedAt);
        out.put("retentionDays", c.cfg() == null ? 30 : c.cfg().trashRetentionDays());
        e.response().json(200, out);
    }

    /**
     * 属主批注解析：非属主/不存在 → 404（不可见=不存在）；allowDeleted=true（DELETE 幂等路径）时
     * 已删行亦放行，否则（PUT 路径）已删 → 404。
     */
    private static DocAnnotation requireOwnedAnnotation(HttpExchange e, DocsEndpoints.Ctx c, boolean allowDeleted) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        if (id == null || id.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少批注 id");
        }
        DocAnnotation a = c.data().mapper(DocAnnotationMapper.class).findById(id.trim());
        if (a == null || !userId.equals(a.getUserId())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "批注不存在: " + id);
        }
        if (a.getDeletedAt() != null && !allowDeleted) {
            throw new ApiException(ErrorCode.NOT_FOUND, "批注已删除: " + a.getId());
        }
        return a;
    }

    // ---------- 工具 ----------

    /** DTO：anchor 解析回 JSON 对象返回（存储为规范串；解析失败兜底原样字符串——正常不可达）。 */
    static Map<String, Object> dto(DocAnnotation a, boolean withUser) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", a.getId());
        if (withUser) {
            out.put("userId", a.getUserId());
        }
        out.put("docId", a.getDocId());
        out.put("blockDocId", a.getBlockDocId());
        out.put("anchorKind", a.getAnchorKind());
        out.put("anchor", parseAnchor(a.getAnchor()));
        out.put("body", a.getBody());
        out.put("color", a.getColor());
        out.put("resolved", Boolean.TRUE.equals(a.getResolved()));
        out.put("createdAt", a.getCreatedAt());
        out.put("updatedAt", a.getUpdatedAt());
        out.put("rev", a.getRev());
        return out;
    }

    private static Object parseAnchor(String anchor) {
        try {
            return JSON.readValue(anchor, Object.class);
        } catch (Exception failure) {
            return anchor;
        }
    }

    /** 锚规范串：Jackson 读+写（对象键序保留；语义等价但空白/键序差异的重复锚可被检出）。 */
    private static String canonical(Object anchorRaw) {
        try {
            return JSON.writeValueAsString(anchorRaw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.VALIDATION, "anchor JSON 序列化失败: " + failure.getMessage());
        }
    }

    private static String encodeCursor(DocAnnotation a) {
        LocalDateTime ts = a.getUpdatedAt();
        long micros = ts.toEpochSecond(ZoneOffset.UTC) * 1_000_000L + ts.getNano() / 1000;
        String raw = micros + ":" + a.getId();
        return Base64.getUrlEncoder().withoutPadding().encodeToString(raw.getBytes(StandardCharsets.UTF_8));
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

    private static String stringOf(Object v) {
        return v == null ? null : String.valueOf(v);
    }

    private static String blankToNull(String v) {
        return v == null || v.isBlank() ? null : v.trim();
    }

    private static String firstNonBlank(String a, String b) {
        String ra = blankToNull(a);
        return ra != null ? ra : blankToNull(b);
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
