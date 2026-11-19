package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// games 表（同步实体，LWW 语义）。C1c：资料列扩 summary/releaseDate/coverUrl/rating（目录中心批次）。
public final class Games {
    private Games() {}

    public record Row(String id, String userId, String title, String normalizedTitle,
                      String summary, String releaseDate, String coverUrl, Double rating,
                      long version, boolean deleted, String updatedAt) {}

    private static final String COLS = "id, user_id, title, normalized_title, summary, release_date, cover_url, rating, version, deleted, updated_at";

    static Row mapRow(Map<String, Object> m) {
        Object rating = m.get("rating");
        Object userId = m.get("user_id");
        return new Row(String.valueOf(m.get("id")),
                userId == null ? null : String.valueOf(userId),
                String.valueOf(m.get("title")),
                String.valueOf(m.get("normalized_title")),
                m.get("summary") == null ? null : String.valueOf(m.get("summary")),
                m.get("release_date") == null ? null : String.valueOf(m.get("release_date")),
                m.get("cover_url") == null ? null : String.valueOf(m.get("cover_url")),
                rating == null ? null : ((Number) rating).doubleValue(),
                ((Number) m.getOrDefault("version", 1)).longValue(),
                asFlag(m.get("deleted")),
                String.valueOf(m.get("updated_at")));
    }

    /// deleted 列三态容错（MySQL Connector/J 对 TINYINT(1) 返回 Boolean；H2 返回数字）。
    static boolean asFlag(Object v) {
        if (v == null) return false;
        if (v instanceof Boolean b) return b;
        if (v instanceof Number n) return n.intValue() == 1;
        return "true".equals(String.valueOf(v)) || "1".equals(String.valueOf(v));
    }

    public static Row find(String id, String userId) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s,
                "SELECT " + COLS + " FROM games WHERE id = ? AND user_id = ?", id, userId);
            return row == null ? null : mapRow(row);
        });
    }

    /// 管理员目录台（C1d）：跨租户读取。
    public static Row findById(String id) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT " + COLS + " FROM games WHERE id = ?", id);
            return row == null ? null : mapRow(row);
        });
    }

    /// 空串→NULL（DATE 列不接受 ''）。
    static Object dateOrNull(String releaseDate) {
        return releaseDate == null || releaseDate.isBlank() ? null : releaseDate;
    }

    /// 服务端幂等 upsert（LWW + force，C1c 资料列扩），返回最终版本；0 = 冲突未应用。
    public static long upsertIfNewer(String id, String userId, String title, String normalizedTitle,
                                     String summary, String releaseDate, String coverUrl, Double rating,
                                     long version, boolean force) {
        return Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO games(id, user_id, title, normalized_title, summary, release_date, cover_url, rating, version, deleted, updated_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, 0, CURRENT_TIMESTAMP(6))",
                        id, userId, title, normalizedTitle, summary, dateOrNull(releaseDate), coverUrl, rating, version);
                return version;
            }
            if (force || version > cur.version()) {
                Q.exec(s, "UPDATE games SET title = ?, normalized_title = ?, summary = ?, release_date = ?, cover_url = ?, rating = ?, version = ?, updated_at = CURRENT_TIMESTAMP(6) WHERE id = ?",
                        title, normalizedTitle, summary, dateOrNull(releaseDate), coverUrl, rating, version, id);
                return version;
            }
            return 0L;
        });
    }

    // ===== C1d 管理员目录台 =====

    public record ImportRow(String title, String summary, String releaseDate, String coverUrl, Double rating) {}
    public record BatchResult(int imported, int skipped, java.util.List<Row> rows) {}

    /// 目录列表（deleted=0；?q= 归一化标题模糊过滤）。
    public static java.util.List<Row> listAdmin(String query, int limit) {
        String like = "%" + (query == null ? "" : query.trim().toLowerCase()) + "%";
        return Db.inTx(s -> {
            var rows = Q.list(s,
                "SELECT " + COLS + " FROM games WHERE deleted = 0 AND normalized_title LIKE ? ORDER BY updated_at DESC, id LIMIT ?",
                like, limit);
            var out = new java.util.ArrayList<Row>();
            for (var m : rows) out.add(mapRow(m));
            return out;
        });
    }

    /// 新建全局目录条目（user_id NULL = 服务端目录源，不落入任何单个用户快照）。
    public static Row insertGlobal(String title, String normalized, String summary, String releaseDate, String coverUrl, Double rating) {
        String id = java.util.UUID.randomUUID().toString();
        Db.inTx(s -> {
            Q.exec(s, "INSERT INTO games(id, user_id, title, normalized_title, summary, release_date, cover_url, rating, version, deleted, updated_at) VALUES(?, NULL, ?, ?, ?, ?, ?, ?, 1, 0, CURRENT_TIMESTAMP(6))",
                    id, title, normalized, summary, dateOrNull(releaseDate), coverUrl, rating);
            return null;
        });
        return findById(id);
    }

    /// 管理员编辑：全字段替换 + 版本自增（journal 带新版本，客户端 LWW 应用）。
    public static Row updateAdmin(String id, String title, String normalized, String summary, String releaseDate, String coverUrl, Double rating) {
        Db.inTx(s -> {
            Q.exec(s, "UPDATE games SET title = ?, normalized_title = ?, summary = ?, release_date = ?, cover_url = ?, rating = ?, version = version + 1, updated_at = CURRENT_TIMESTAMP(6) WHERE id = ?",
                    title, normalized, summary, dateOrNull(releaseDate), coverUrl, rating, id);
            return null;
        });
        return findById(id);
    }

    /// 真实日历校验（YYYY-MM-DD 且月/日合法；MySQL 对 2020-13-40 会直接抛 Data truncation）。
    public static boolean validDate(String s) {
        try {
            java.time.LocalDate.parse(s);
            return true;
        } catch (Exception e) {
            return false;
        }
    }

    /// 批量导入：批内按 normalized_title 去重（先到先得）；空标题/非法日期行跳过（与客户端解析口径一致）。
    public static BatchResult importBatch(java.util.List<ImportRow> rows) {
        var seen = new java.util.LinkedHashSet<String>();
        var imported = new java.util.ArrayList<Row>();
        int skipped = 0;
        for (var r : rows) {
            String title = r.title() == null ? "" : r.title().trim();
            if (title.isEmpty()) { skipped++; continue; }
            String normalized = title.toLowerCase();
            if (!seen.add(normalized)) { skipped++; continue; }
            String rd = r.releaseDate() == null || r.releaseDate().isBlank() ? null : r.releaseDate().trim();
            if (rd != null && !validDate(rd)) { skipped++; continue; }
            imported.add(insertGlobal(title, normalized, r.summary(), rd, r.coverUrl(), r.rating()));
        }
        return new BatchResult(imported.size(), skipped, imported);
    }

    public static void markDeleted(String id, String userId, long version) {
        Db.inTx(s -> {
            var cur = find(id, userId);
            if (cur == null) {
                Q.exec(s, "INSERT INTO games(id, user_id, title, normalized_title, version, deleted, updated_at) VALUES(?, ?, '', '', ?, 1, NOW(6))",
                        id, userId, version);
            } else if (version > cur.version()) {
                Q.exec(s, "UPDATE games SET version = ?, deleted = 1, updated_at = NOW(6) WHERE id = ?", version, id);
            }
            return null;
        });
    }
}