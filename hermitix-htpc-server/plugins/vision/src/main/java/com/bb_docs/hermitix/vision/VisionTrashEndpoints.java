package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.vision.mapper.PhotoTrashMapper;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionTrashService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 回收站路由（VIS-35，M3）：列表/还原（单张+批量）/彻底删/清空/到期清理。
 * VisionEndpoints 已较大——本类承载全部新逻辑，由 VisionEndpoints.register 单行装配；
 * 认证沿用 VisionGuard（Bearer/token），权限口径=属主（不可见=不存在）。
 */
final class VisionTrashEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private VisionTrashEndpoints() {
    }

    static void register(Router router, VisionEndpoints.Ctx c) {
        Middleware guard = VisionGuard.guard(c.auth());
        router.get("/api/vision/trash", guard, e -> list(e, c));
        router.post("/api/vision/trash/restore", guard, e -> restore(e, c));
        router.post("/api/vision/trash/purge-expired", guard, e -> purgeExpired(e, c));
        router.delete("/api/vision/trash", guard, e -> purgeAll(e, c));
        router.delete("/api/vision/trash/{photoId}", guard, e -> purgeOne(e, c));
    }

    /** GET /api/vision/trash?limit&offset — 回收站列表（先惰性清理到期项再列；「到期才彻底删」的读侧落点）。 */
    private static void list(HttpExchange e, VisionEndpoints.Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(parseIntOr(q.get("limit"), 60), 1, 500);
        int offset = Math.max(0, parseIntOr(q.get("offset"), 0));
        try {
            // 惰性清理：存储降级/单张失败均不阻断列表（下次访问重试；到期项本就不可见）
            service(c).purgeExpired();
        } catch (RuntimeException cleanupFailure) {
            // 吞掉：列表读路径不因清理失败 500
        }
        PhotoTrashMapper tm = c.data().mapper(PhotoTrashMapper.class);
        List<Photo> rows = tm.listTrashed(userId, limit, offset);
        long total = tm.countTrashed(userId);
        LocalDateTime now = LocalDateTime.now();
        List<Map<String, Object>> items = new ArrayList<>();
        for (Photo p : rows) {
            items.add(VisionTrashService.toItem(p, now));
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("total", total);
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    /** POST /api/vision/trash/restore {"photoIds":[...]} — 单张/批量还原（部分成功语义；回原时间线位置）。 */
    private static void restore(HttpExchange e, VisionEndpoints.Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        List<String> photoIds = stringList(jsonBody(e), "photoIds");
        e.response().json(200, service(c).restore(userId, photoIds));
    }

    /** DELETE /api/vision/trash/{photoId} — 彻底删除单张（CT-13：204 无 body；仅属主）。 */
    private static void purgeOne(HttpExchange e, VisionEndpoints.Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        String photoId = e.request().pathVar("photoId");
        if (photoId == null || photoId.isBlank()) {
            throw ApiException.badRequest("缺少 photo id");
        }
        service(c).purge(userId, photoId.trim());
        e.response().noContent();
    }

    /** DELETE /api/vision/trash — 清空回收站（仅本人已删照片；显式动作不受 30 天限制）。 */
    private static void purgeAll(HttpExchange e, VisionEndpoints.Ctx c) {
        String userId = VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, service(c).purgeAll(userId));
    }

    /** POST /api/vision/trash/purge-expired — 手动触发到期清理（前端[立即清理]动作/运维入口；任意认证用户）。 */
    private static void purgeExpired(HttpExchange e, VisionEndpoints.Ctx c) {
        VisionGuard.userIdOf(e, c.auth());
        e.response().json(200, service(c).purgeExpired());
    }

    private static VisionTrashService service(VisionEndpoints.Ctx c) {
        return VisionTrashService.of(c.data(), c.storage(), c.events());
    }

    // ---------- 工具（与 VisionEndpoints 私有工具同口径；独立成类避免跨文件可见性扩散） ----------

    private static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            return null;
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(com.bb_docs.hermitix.server.api.http.ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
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

    private static int parseIntOr(String v, int def) {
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
