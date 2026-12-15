package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.DocTrashMapper;
import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.docs.service.DocsTrashService;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 回收站路由（OFF-25；DocsEndpoints 已较大——本类承载全部新逻辑，由 DocsEndpoints.register 装配；
 * 认证沿用 DocsGuard，权限口径=属主（不可见=不存在）。形态对齐 VisionTrashEndpoints 先例。
 *
 * <p>契约五路由：GET /api/docs/trash（两实体族合并列表，deleted_at 倒序分页+惰性到期清理）；
 * POST /api/docs/trash/restore（批量还原，部分成功语义）；POST /api/docs/trash/purge-expired
 * （手动触发到期清理，任意认证用户，含到期批注）；DELETE /api/docs/trash（清空，仅本人）；
 * DELETE /api/docs/trash/{id}（彻底删单项，204 无 body）。静态段 trash 先于 /api/docs/{id} 注册。
 */
final class DocsTrashEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final int DEFAULT_LIMIT = 60;
    private static final int MAX_LIMIT = 500;

    private DocsTrashEndpoints() {
    }

    static void register(Router router, DocsEndpoints.Ctx c) {
        Middleware guard = DocsGuard.guard(c.auth());
        router.get("/api/docs/trash", guard, e -> list(e, c));
        router.post("/api/docs/trash/restore", guard, e -> restore(e, c));
        router.post("/api/docs/trash/purge-expired", guard, e -> purgeExpired(e, c));
        router.delete("/api/docs/trash", guard, e -> purgeAll(e, c));
        router.delete("/api/docs/trash/{id}", guard, e -> purgeOne(e, c));
    }

    /** GET /api/docs/trash?limit&offset — 合并列表（先惰性清理到期项再列；「到期才彻底删」的读侧落点）。 */
    @SuppressWarnings("unchecked")
    private static void list(HttpExchange e, DocsEndpoints.Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), DEFAULT_LIMIT), 1, MAX_LIMIT);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        try {
            // 惰性清理：存储降级/单张失败均不阻断列表（下次访问重试；到期项本就不可见）
            service(c).purgeExpired();
        } catch (RuntimeException cleanupFailure) {
            // 吞掉：列表读路径不因清理失败 500
        }
        DocTrashMapper tm = c.data().mapper(DocTrashMapper.class);
        int fetch = limit + offset;
        LocalDateTime now = LocalDateTime.now();
        List<Map<String, Object>> merged = new ArrayList<>();
        for (DocItem d : tm.listTrashedDocs(userId, fetch, 0)) {
            merged.add(DocsTrashService.toTrashItem(DocsTrashService.KIND_DOC, d.getId(), d.getTitle(),
                    d.getFormat(), d.getFileSize(), d.getDeletedAt(), d.getPurgeAfter(), now));
        }
        for (BlockDoc b : tm.listTrashedBlocks(userId, fetch, 0)) {
            merged.add(DocsTrashService.toTrashItem(DocsTrashService.KIND_BLOCK, b.getId(), b.getTitle(),
                    null, null, b.getDeletedAt(), b.getPurgeAfter(), now));
        }
        merged.sort(Comparator.comparing((Map<String, Object> m) -> (LocalDateTime) m.get("deletedAt")).reversed()
                .thenComparing(m -> String.valueOf(m.get("id"))));
        List<Map<String, Object>> page = offset >= merged.size()
                ? List.of()
                : merged.subList(offset, Math.min(offset + limit, merged.size()));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", page);
        out.put("total", tm.countTrashedDocs(userId) + tm.countTrashedBlocks(userId));
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    /** POST /api/docs/trash/restore {"ids":[...]} — 单张/批量还原（部分成功语义；回原位置）。 */
    private static void restore(HttpExchange e, DocsEndpoints.Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        List<String> ids = stringList(jsonBody(e), "ids");
        e.response().json(200, service(c).restore(userId, ids));
    }

    /** DELETE /api/docs/trash/{id} — 彻底删除单项（204 无 body；仅属主且须在回收站内）。 */
    private static void purgeOne(HttpExchange e, DocsEndpoints.Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        if (id == null || id.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 id");
        }
        service(c).purge(userId, id.trim());
        e.response().noContent();
    }

    /** DELETE /api/docs/trash — 清空回收站（仅本人已删项；显式动作不受保留期限制）。 */
    private static void purgeAll(HttpExchange e, DocsEndpoints.Ctx c) {
        String userId = DocsGuard.userIdOf(e, c.auth());
        e.response().json(200, service(c).purgeAll(userId));
    }

    /** POST /api/docs/trash/purge-expired — 手动触发到期清理（前端[立即清理]/运维入口；任意认证用户）。 */
    private static void purgeExpired(HttpExchange e, DocsEndpoints.Ctx c) {
        DocsGuard.userIdOf(e, c.auth());
        e.response().json(200, service(c).purgeExpired());
    }

    private static DocsTrashService service(DocsEndpoints.Ctx c) {
        return DocsTrashService.of(c.data(), c.storage(), c.cfg(), c.events());
    }

    // ---------- 工具（与 DocsAnnotationEndpoints 私有工具同口径；独立成类避免跨文件可见性扩散） ----------

    private static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            return null;
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static List<String> stringList(JsonNode node, String field) {
        JsonNode arr = node == null ? null : node.get(field);
        if (arr == null || !arr.isArray()) {
            return List.of();
        }
        List<String> out = new ArrayList<>();
        arr.forEach(v -> {
            if (v != null && !v.isNull() && !v.asText().isBlank()) {
                out.add(v.asText().trim());
            }
        });
        return out;
    }

    private static int intOf(String v, int def) {
        if (v == null || v.isBlank()) {
            return def;
        }
        try {
            return Integer.parseInt(v.trim());
        } catch (NumberFormatException failure) {
            return def;
        }
    }

    private static int clamp(int v, int min, int max) {
        return Math.max(min, Math.min(max, v));
    }
}
