package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// favorites 同步实体（LWW）。
public final class Favorites {
    private Favorites() {}

    public record Row(String id, String userId, String gameId, long version, boolean deleted, String updatedAt) {}

    private static Row mapRow(Map<String, Object> m) {
        return new Row(String.valueOf(m.get("id")), String.valueOf(m.get("user_id")),
                String.valueOf(m.get("game_id")),
                ((Number) m.getOrDefault("version", 1)).longValue(),
                ((Number) m.getOrDefault("deleted", 0)).intValue() == 1,
                String.valueOf(m.get("updated_at")));
    }

    public static Row find(String id, String userId) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s,
                "SELECT id, user_id, game_id, version, deleted, updated_at FROM favorites WHERE id = ? AND user_id = ?", id, userId);
            return row == null ? null : mapRow(row);
        });
    }

    public static long upsertIfNewer(String id, String userId, String gameId, long version) {
        return Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO favorites(id, user_id, game_id, version, deleted, updated_at) VALUES(?, ?, ?, ?, 0, NOW(6))",
                        id, userId, gameId, version);
                return version;
            }
            if (version > cur.version()) {
                Q.exec(s, "UPDATE favorites SET game_id = ?, version = ?, deleted = 0, updated_at = NOW(6) WHERE id = ?", gameId, version, id);
                return version;
            }
            return 0L;
        });
    }

    public static void markDeleted(String id, String userId, long version) {
        Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO favorites(id, user_id, game_id, version, deleted, updated_at) VALUES(?, ?, '', ?, 1, NOW(6))",
                        id, userId, version);
            } else if (version > cur.version()) {
                Q.exec(s, "UPDATE favorites SET version = ?, deleted = 1, updated_at = NOW(6) WHERE id = ?", version, id);
            }
            return null;
        });
    }
}
