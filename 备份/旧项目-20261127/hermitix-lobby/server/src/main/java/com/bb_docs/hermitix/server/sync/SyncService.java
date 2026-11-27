package com.bb_docs.hermitix.server.sync;

import com.bb_docs.hermitix.server.db.Db;
import com.bb_docs.hermitix.server.db.EmulatorProfiles;
import com.bb_docs.hermitix.server.db.Favorites;
import com.bb_docs.hermitix.server.db.GameTags;
import com.bb_docs.hermitix.server.db.Games;
import com.bb_docs.hermitix.server.db.Tags;
import com.bb_docs.hermitix.server.db.Pull;
import com.bb_docs.hermitix.server.db.Q;
import com.bb_docs.hermitix.server.db.SyncJournal;
import java.util.List;
import java.util.Map;

/// 同步应用与分发（无 Spring，纯 Java 编排）。
public final class SyncService {
    /// 广播器（有变更时触发所有 WS 客户端重新拉取）。
    public interface Broadcaster {
        void broadcast(String event, String payload);
    }

    private final Broadcaster broadcaster;

    public SyncService(Broadcaster broadcaster) {
        this.broadcaster = broadcaster;
    }

    /// accepted = 已应用变更的 entity_id 列表（客户端 mark_pushed 按 id 匹配）；cursor = 本批最后一条 journal id。
    public record PushResult(List<String> acceptedIds, List<Map<String, Object>> conflicts, long cursor) {}

    /// 应用一批变更（LWW + force 覆盖），写 journal，广播。
    @SuppressWarnings("unchecked")
    public PushResult apply(String userId, List<Map<String, Object>> changes) {
        var acceptedIds = new java.util.ArrayList<String>();
        var conflicts = new java.util.ArrayList<Map<String, Object>>();
        long cursor = 0L;
        for (var ch : changes) {
            String entity = (String) ch.get("entity");
            String id = (String) ch.get("id");
            String op = (String) ch.get("op");
            long version = ((Number) ch.getOrDefault("version", 1L)).longValue();
            boolean force = Boolean.parseBoolean(String.valueOf(ch.getOrDefault("force", "false")));
            // payload 可能是字符串（客户端直传 JSON）或 Map（Jackson 反序列化）；
            // String.valueOf(Map) 产出 {k=v} 非 JSON，写 JSON 列会炸 —— 必须走 Json.write
            Object rawPayload = ch.get("payload");
            String payload = rawPayload == null ? "{}"
                    : (rawPayload instanceof String s && !s.isBlank() ? s
                    : com.bb_docs.hermitix.server.http.Json.write(rawPayload));

            long result = applyOne(userId, entity, id, op, version, force, payload);
            if (result > 0) {
                acceptedIds.add(id);
                cursor = SyncJournal.append(userId, entity, id, op, version, payload);
            } else if (result == 0L) {
                conflicts.add(Map.of("entity", entity, "id", id, "reason", "server-newer"));
            }
        }
        if (!acceptedIds.isEmpty()) {
            broadcaster.broadcast("sync.pull", "{\"source\":\"push\"}");
        }
        return new PushResult(acceptedIds, conflicts, cursor);
    }

    /// 返回 accepted>0 的最终版本；0=冲突未应用；-1=未知实体。
    long applyOne(String userId, String entity, String id, String op, long version, boolean force, String payload) {
        return switch (entity) {
            case "games" -> applyGames(userId, id, op, version, force, payload);
            case "favorites" -> applyFavorites(userId, id, op, version, force, payload);
            case "game_tags" -> applyGameTags(userId, op, payload);
            case "emulator_profiles" -> applyEmulatorProfiles(userId, id, op, version, force, payload);
            case "tags" -> applyTags(userId, id, op, version, force, payload);
            default -> -1L;
        };
    }

    private long applyGames(String userId, String id, String op, long version, boolean force, String payload) {
        if ("delete".equals(op)) {
            Games.markDeleted(id, userId, version);
            return version;
        }
        var node = com.bb_docs.hermitix.server.http.Json2.parse(payload);
        String title = node.str("title");
        String normalized = node.str("normalizedTitle");
        // C1c：资料六列全量落库（payload 缺字段 → 置 NULL/默认）
        return Games.upsertIfNewer(id, userId, title == null ? "" : title, normalized == null ? "" : normalized,
                node.str("summary"), node.str("releaseDate"), node.str("coverUrl"), node.num("rating"), version, force);
    }

    /// game_tags 关联（P5）：payload {gameId, tagId}；delete 亦依赖 payload 定位（键为复合，非单列 id）。
    private long applyGameTags(String userId, String op, String payload) {
        var node = com.bb_docs.hermitix.server.http.Json2.parse(payload);
        String gameId = node.str("gameId");
        String tagId = node.str("tagId");
        if (gameId == null || gameId.isBlank() || tagId == null || tagId.isBlank()) return 0L;
        if ("delete".equals(op)) return GameTags.softDelete(userId, gameId, tagId);
        return GameTags.upsert(userId, gameId, tagId);
    }

    /// emulator_profiles（P7）：user scope + 平台列，LWW + 软删。
    private long applyEmulatorProfiles(String userId, String id, String op, long version, boolean force, String payload) {
        if ("delete".equals(op)) {
            EmulatorProfiles.markDeleted(id, userId, version);
            return version;
        }
        var node = com.bb_docs.hermitix.server.http.Json2.parse(payload);
        String name = node.str("name");
        String system = node.str("systemName");
        String os = node.str("os");
        String arch = node.str("arch");
        String mode = node.str("launchMode");
        return EmulatorProfiles.upsertIfNewer(id, userId,
                name == null ? "" : name,
                system == null ? "" : system,
                os == null ? "" : os,
                arch == null ? "x64" : arch,
                node.str("executablePath"), node.str("argsTemplate"), node.str("romExtensions"),
                mode == null ? "direct" : mode,
                version, force);
    }

    private long applyFavorites(String userId, String id, String op, long version, boolean force, String payload) {
        if ("delete".equals(op)) {
            Favorites.markDeleted(id, userId, version);
            return version;
        }
        var node = com.bb_docs.hermitix.server.http.Json2.parse(payload);
        String gameId = node.str("gameId");
        return Favorites.upsertIfNewer(id, userId, gameId == null ? "" : gameId, version);
    }

    /// tags 落库（T-E9-04 策略 B：标签字典多端一致；game_tags 关联保持本地）。
    private long applyTags(String userId, String id, String op, long version, boolean force, String payload) {
        if ("delete".equals(op)) {
            Tags.markDeleted(id, userId, version);
            return version;
        }
        var node = com.bb_docs.hermitix.server.http.Json2.parse(payload);
        String name = node.str("name");
        String color = node.str("color");
        return Tags.upsertIfNewer(id, userId, name, color, version, force);
    }

    /// 通用实体（play_sessions/templates/tags）：仅同步版本/软删标记（列结构异构，payload 不落库）。
    private long applyGeneric(String userId, String entity, String id, String op, long version, boolean force) {
        String table = entityTable(entity);
        if (table == null) return -1L;
        if ("delete".equals(op)) {
            Db.inTx(s -> {
                Q.exec(s, "UPDATE " + table + " SET deleted = 1, version = #{p0}, updated_at = NOW(6) WHERE id = #{p1} AND user_id = #{p2}", version, id, userId);
                return null;
            });
            return version;
        }
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT version FROM " + table + " WHERE id = #{p0} AND user_id = #{p1}", id, userId);
            if (row == null) {
                Q.exec(s, "INSERT INTO " + table + "(id, user_id, version, deleted, updated_at) VALUES(#{p0}, #{p1}, #{p2}, 0, NOW(6))",
                        id, userId, version);
                return version;
            }
            long cur = ((Number) row.getOrDefault("version", 1L)).longValue();
            if (force || version > cur) {
                Q.exec(s, "UPDATE " + table + " SET version = #{p0}, deleted = 0, updated_at = NOW(6) WHERE id = #{p1}", version, id);
                return version;
            }
            return 0L;
        });
    }

    static String entityTable(String entity) {
        return switch (entity) {
            case "play_sessions" -> "play_sessions";
            case "emulator_profile_templates" -> "emulator_profile_templates";
            case "tags" -> "tags";
            default -> null;
        };
    }

    /// 拉取（cursor=0 → 快照）。
    public List<Pull.Entry> pull(String userId, long cursor, int limit) {
        if (cursor <= 0) {
            return Pull.snapshot(userId, limit);
        }
        return Pull.changes(userId, cursor, limit);
    }
}