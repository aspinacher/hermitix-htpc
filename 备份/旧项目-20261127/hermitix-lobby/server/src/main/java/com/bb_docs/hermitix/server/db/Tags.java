package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// tags 同步实体（T-E9-04 / 策略 B：标签字典多端一致；game_tags 关联保持本地）。
public final class Tags {
    private Tags() {}

    public record Row(String id, String userId, String name, String color, long version, boolean deleted, String updatedAt) {}

    private static Row mapRow(Map<String, Object> m) {
        Object color = m.get("color");
        return new Row(String.valueOf(m.get("id")), String.valueOf(m.get("user_id")),
                String.valueOf(m.get("name")), color == null ? null : String.valueOf(color),
                ((Number) m.getOrDefault("version", 1)).longValue(),
                ((Number) m.getOrDefault("deleted", 0)).intValue() == 1,
                String.valueOf(m.get("updated_at")));
    }

    private static Row find(String id, String userId) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s,
                "SELECT id, user_id, name, color, version, deleted, updated_at FROM tags WHERE id = ? AND user_id = ?", id, userId);
            return row == null ? null : mapRow(row);
        });
    }

    /// LWW 写入（name/color 落库）；返回最终版本，0=冲突未应用。
    public static long upsertIfNewer(String id, String userId, String name, String color, long version, boolean force) {
        return Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO tags(id, user_id, name, color, version, deleted, updated_at) VALUES(?, ?, ?, ?, ?, 0, NOW(6))",
                        id, userId, name == null ? "" : name, color, version);
                return version;
            }
            if (force || version > cur.version()) {
                Q.exec(s, "UPDATE tags SET name = ?, color = ?, version = ?, deleted = 0, updated_at = NOW(6) WHERE id = ?",
                        name == null ? "" : name, color, version, id);
                return version;
            }
            return 0L;
        });
    }

    public static void markDeleted(String id, String userId, long version) {
        Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO tags(id, user_id, name, color, version, deleted, updated_at) VALUES(?, ?, '', NULL, ?, 1, NOW(6))",
                        id, userId, version);
            } else if (version > cur.version()) {
                Q.exec(s, "UPDATE tags SET version = ?, deleted = 1, updated_at = NOW(6) WHERE id = ?", version, id);
            }
            return null;
        });
    }
}