package com.bb_docs.hermitix.server.web;

import com.bb_docs.hermitix.server.db.Pull;
import com.bb_docs.hermitix.server.http.Ctx;
import com.bb_docs.hermitix.server.http.Json;
import com.bb_docs.hermitix.server.sync.SyncService;
import java.util.List;
import java.util.Map;

/// 同步 push/pull。
public final class SyncRoutes {
    private SyncRoutes() {}

    @SuppressWarnings("unchecked")
    public static void push(Ctx ctx, SyncService sync) {
        var node = com.bb_docs.hermitix.server.http.Json2.parse(ctx.body);
        var changesNode = node.raw().get("changes");
        var userId = ctx.attr("userId", String.class);
        var changes = new java.util.ArrayList<Map<String, Object>>();
        if (changesNode != null && changesNode.isArray()) {
            changesNode.forEach(c -> changes.add(Json.MAPPER.convertValue(c, Map.class)));
        }
        var result = sync.apply(userId, changes);
        // wire 契约：accepted 必须是 entity_id 列表（客户端 mark_pushed 按 id 匹配），另带 nextCursor（客户端必填字段）
        ctx.json(200, Map.of("accepted", result.acceptedIds(), "conflicts", result.conflicts(), "nextCursor", result.cursor()));
    }

    public static void pull(Ctx ctx, SyncService sync) {
        var userId = ctx.attr("userId", String.class);
        long cursor = Long.parseLong(ctx.query("cursor", "0"));
        int limit = Integer.parseInt(ctx.query("limit", "100"));
        var changes = sync.pull(userId, cursor, limit);
        var rows = changes.stream()
                .map(e -> Map.of("cursor", e.cursor(), "entity", e.entity(), "id", e.id(), "op", e.op(),
                        "version", e.version(), "payload", payloadAsNode(e.payload()), "updatedAt", e.updatedAt()))
                .toList();
        // wire 契约：hasMore = 本页取满（客户端据此分页续拉）；payload 必须是 JSON 对象（客户端 ChangeWire.payload 为 Value）
        boolean hasMore = rows.size() >= limit;
        ctx.json(200, Map.of("changes", rows, "nextCursor", changes.isEmpty() ? cursor : changes.get(changes.size() - 1).cursor(),
                "hasMore", hasMore));
    }

    /// journal payload（JSON 字符串）→ JSON 节点（客户端 ChangeWire.payload 为 Value，字符串会被当成标量丢字段）。
    private static Object payloadAsNode(String payload) {
        String p = payload == null || payload.isBlank() ? "{}" : payload;
        try {
            return Json.MAPPER.readTree(p);
        } catch (Exception e) {
            return p;
        }
    }
}