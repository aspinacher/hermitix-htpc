package com.bb_docs.hermitix.taxonomy;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.fasterxml.jackson.databind.JsonNode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.taxonomy.mapper.TaxMapper;
import com.bb_docs.hermitix.taxonomy.model.TaxDimension;
import com.bb_docs.hermitix.taxonomy.model.TaxNode;
import com.bb_docs.hermitix.taxonomy.service.TaxGuard;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.regex.Pattern;

/**
 * 可配置分类体系端点（设计文档 2026-12-13 §三）：
 * 维度 CRUD（用户可配置）· 维度内多级值树 · 条目↔维度值链接 · 按维度筛选条目。
 * 维度按 (domain, user) 隔离；域为小写标识（music/video/book/docs/learn/game/vision…）。
 */
public final class TaxEndpoints {

    private static final Pattern DOMAIN = Pattern.compile("^[a-z]{2,16}$");
    private static final Pattern SAFE_NAME = Pattern.compile("^[^;|\\r\\n\\/\\\\]{1,255}$");

    public record Ctx(DataAccess data, AuthService auth) {
        public TaxMapper mapper() {
            return data.mapper(TaxMapper.class);
        }
    }

    private TaxEndpoints() {
    }

    public static void register(Router router, Ctx c) {
        var guard = TaxGuard.guard(c.auth());
        router.get("/api/tax/{domain}/dimensions", guard, e -> listDimensions(e, c));
        router.post("/api/tax/{domain}/dimensions", guard, e -> createDimension(e, c));
        router.put("/api/tax/{domain}/dimensions/{id}", guard, e -> updateDimension(e, c));
        router.delete("/api/tax/{domain}/dimensions/{id}", guard, e -> deleteDimension(e, c));
        router.get("/api/tax/{domain}/dimensions/{id}/nodes", guard, e -> listNodes(e, c));
        router.post("/api/tax/{domain}/dimensions/{id}/nodes", guard, e -> createNode(e, c));
        router.put("/api/tax/{domain}/dimensions/{id}/nodes/{nodeId}", guard, e -> updateNode(e, c));
        router.delete("/api/tax/{domain}/dimensions/{id}/nodes/{nodeId}", guard, e -> deleteNode(e, c));
        router.get("/api/tax/{domain}/items/{itemId}/nodes", guard, e -> itemNodes(e, c));
        router.post("/api/tax/{domain}/items/{itemId}/nodes", guard, e -> linkItem(e, c));
        router.delete("/api/tax/{domain}/items/{itemId}/nodes/{nodeId}", guard, e -> unlinkItem(e, c));
        router.get("/api/tax/{domain}/items", guard, e -> itemsByNode(e, c));
    }

    /** 请求体 JSON 便捷读取（模式同 vision 的 Body 封装）。 */
    public record Body(JsonNode node) {
        public java.util.Optional<String> pathOptional(String field) {
            JsonNode v = node == null ? null : node.path(field);
            return v == null || v.isMissingNode() || v.isNull() ? java.util.Optional.empty()
                    : java.util.Optional.of(v.asText());
        }
    }

    private static Body textBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            return new Body(null);
        }
        try {
            return new Body(new com.fasterxml.jackson.databind.ObjectMapper().readTree(raw));
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static void requireDomain(String domain) {
        if (domain == null || !DOMAIN.matcher(domain).matches()) {
            throw new ApiException(ErrorCode.VALIDATION, "非法域标识: " + domain);
        }
    }

    private static void requireName(String name) {
        if (name == null || name.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "name 必填");
        }
        if (!SAFE_NAME.matcher(name).matches()) {
            throw new ApiException(ErrorCode.VALIDATION, "名称含非法字符（; | / \\ 与换行禁用）");
        }
    }

    private static TaxDimension ownedDimension(TaxMapper m, String id, String userId) {
        TaxDimension d = m.findDimension(id);
        if (d == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "维度不存在: " + id);
        }
        if (!userId.equals(d.getUserId())) {
            throw new ApiException(ErrorCode.FORBIDDEN, "仅维度所有者可操作");
        }
        return d;
    }

    private static TaxNode ownedNode(TaxMapper m, String nodeId, String userId) {
        TaxNode n = m.findNode(nodeId);
        if (n == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "维度值不存在: " + nodeId);
        }
        ownedDimension(m, n.getDimensionId(), userId);
        return n;
    }

    private static void listDimensions(HttpExchange e, Ctx c) {
        requireDomain(e.request().pathVar("domain"));
        String user = TaxGuard.userIdOf(e, c.auth());
        e.response().json(200, c.mapper().listDimensions(e.request().pathVar("domain"), user));
    }

    private static void createDimension(HttpExchange e, Ctx c) {
        requireDomain(e.request().pathVar("domain"));
        String user = TaxGuard.userIdOf(e, c.auth());
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireName(name);
        String domain = e.request().pathVar("domain");
        String trimmed = name.trim();
        boolean exists = c.mapper().listDimensions(domain, user).stream()
                .anyMatch(d -> trimmed.equals(d.getName()));
        if (exists) {
            throw new ApiException(ErrorCode.VALIDATION, "同名维度已存在: " + trimmed);
        }
        TaxDimension d = new TaxDimension();
        d.setId(UUID.randomUUID().toString());
        d.setDomain(domain);
        d.setUserId(user);
        d.setName(trimmed);
        d.setCreatedAt(LocalDateTime.now());
        c.mapper().insertDimension(d);
        e.response().json(200, d);
    }

    private static void updateDimension(HttpExchange e, Ctx c) {
        String user = TaxGuard.userIdOf(e, c.auth());
        ownedDimension(c.mapper(), e.request().pathVar("id"), user);
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireName(name);
        c.mapper().updateDimension(e.request().pathVar("id"), name.trim());
        e.response().json(200, c.mapper().findDimension(e.request().pathVar("id")));
    }

    private static void deleteDimension(HttpExchange e, Ctx c) {
        String user = TaxGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        ownedDimension(c.mapper(), id, user);
        c.mapper().deleteLinksByDimension(id);
        c.mapper().deleteNodesByDimension(id);
        int rows = c.mapper().deleteDimension(id);
        e.response().json(200, Map.of("deleted", rows));
    }

    private static void listNodes(HttpExchange e, Ctx c) {
        String user = TaxGuard.userIdOf(e, c.auth());
        ownedDimension(c.mapper(), e.request().pathVar("id"), user);
        e.response().json(200, c.mapper().listNodes(e.request().pathVar("id")));
    }

    private static void createNode(HttpExchange e, Ctx c) {
        String user = TaxGuard.userIdOf(e, c.auth());
        String dimId = e.request().pathVar("id");
        ownedDimension(c.mapper(), dimId, user);
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireName(name);
        String parentId = b.pathOptional("parentId").orElse(null);
        TaxNode n = new TaxNode();
        n.setId(UUID.randomUUID().toString());
        n.setDimensionId(dimId);
        if (parentId != null && !parentId.isBlank()) {
            TaxNode parent = c.mapper().findNode(parentId);
            if (parent == null || !dimId.equals(parent.getDimensionId())) {
                throw new ApiException(ErrorCode.NOT_FOUND, "父级维度值不存在或不属于该维度");
            }
            n.setParentId(parent.getId());
        }
        n.setName(name.trim());
        n.setCreatedAt(LocalDateTime.now());
        c.mapper().insertNode(n);
        e.response().json(200, n);
    }

    private static void updateNode(HttpExchange e, Ctx c) {
        String user = TaxGuard.userIdOf(e, c.auth());
        String nodeId = e.request().pathVar("nodeId");
        ownedNode(c.mapper(), nodeId, user);
        Body b = textBody(e);
        String name = b.pathOptional("name").orElse(null);
        requireName(name);
        c.mapper().updateNode(nodeId, name.trim());
        e.response().json(200, c.mapper().findNode(nodeId));
    }

    private static void deleteNode(HttpExchange e, Ctx c) {
        String user = TaxGuard.userIdOf(e, c.auth());
        String nodeId = e.request().pathVar("nodeId");
        TaxNode n = ownedNode(c.mapper(), nodeId, user);
        if (c.mapper().countChildren(n.getDimensionId(), nodeId) > 0) {
            throw new ApiException(ErrorCode.VALIDATION, "存在子级值，请先删除子级");
        }
        c.mapper().deleteLinksByNode(nodeId);
        int rows = c.mapper().deleteNode(nodeId);
        e.response().json(200, Map.of("deleted", rows));
    }

    private static void itemNodes(HttpExchange e, Ctx c) {
        requireDomain(e.request().pathVar("domain"));
        List<String> ids = c.mapper().nodeIdsByItem(e.request().pathVar("domain"), e.request().pathVar("itemId"));
        e.response().json(200, ids);
    }

    private static void linkItem(HttpExchange e, Ctx c) {
        requireDomain(e.request().pathVar("domain"));
        String itemId = e.request().pathVar("itemId");
        if (itemId == null || itemId.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "itemId 必填");
        }
        Body b = textBody(e);
        String nodeId = b.pathOptional("nodeId").orElse(null);
        if (nodeId == null || nodeId.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "nodeId 必填");
        }
        TaxNode n = c.mapper().findNode(nodeId);
        if (n == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "维度值不存在: " + nodeId);
        }
        String linkId = UUID.randomUUID().toString();
        int rows = c.mapper().insertLink(linkId, e.request().pathVar("domain"), itemId, nodeId);
        e.response().json(200, Map.of("linked", rows, "itemId", itemId, "nodeId", nodeId));
    }

    private static void unlinkItem(HttpExchange e, Ctx c) {
        requireDomain(e.request().pathVar("domain"));
        int rows = c.mapper().deleteLink(e.request().pathVar("itemId"), e.request().pathVar("nodeId"));
        e.response().json(200, Map.of("unlinked", rows));
    }

    private static void itemsByNode(HttpExchange e, Ctx c) {
        requireDomain(e.request().pathVar("domain"));
        String node = e.request().queryParams().get("node");
        if (node == null || node.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "node 查询参数必填");
        }
        List<String> ids = c.mapper().itemIdsByNode(node);
        e.response().json(200, ids);
    }
}
