package com.bb_docs.hermitix.server.db;

import java.util.List;
import java.util.Map;

/// sync pull：journal 增量 + 快照分发（游标 = journal.id）。
public final class Pull {
    private Pull() {}

    public record Entry(long cursor, String entity, String id, String op, long version, String payload, String updatedAt) {}

    private static boolean asDeleted(Object v) {
        if (v == null) return false;
        if (v instanceof Boolean b) return b;
        return "true".equals(String.valueOf(v)) || "1".equals(String.valueOf(v));
    }

    public static List<Entry> changes(String userId, long afterCursor, int limit) {
        return Db.inTx(s -> {
            var rows = Q.list(s,
                "SELECT j.id AS cursor_id, j.entity, j.entity_id, j.op, j.version, j.payload, j.updated_at FROM sync_journal j " +
                "WHERE j.id > ? ORDER BY j.id LIMIT ?", afterCursor, limit);
            var out = new java.util.ArrayList<Entry>();
            for (var m : rows) {
                out.add(new Entry(
                        ((Number) m.get("cursor_id")).longValue(),
                        String.valueOf(m.get("entity")),
                        String.valueOf(m.get("entity_id")),
                        String.valueOf(m.get("op")),
                        ((Number) m.getOrDefault("version", 1L)).longValue(),
                        m.get("payload") == null ? "{}" : String.valueOf(m.get("payload")),
                        String.valueOf(m.get("updated_at"))));
            }
            return out;
        });
    }

    /// 光标=0 → 全量快照。
    public static List<Entry> snapshot(String userId, int limit) {
        return Db.inTx(s -> {
            var out = new java.util.ArrayList<Entry>();
            for (var m : Q.list(s, "SELECT id, title, normalized_title, summary, release_date, cover_url, rating, version, deleted, updated_at FROM games WHERE user_id = ? ORDER BY updated_at LIMIT ?", userId, limit)) {
                boolean deleted = asDeleted(m.get("deleted"));
                out.add(new Entry(0, "games", String.valueOf(m.get("id")),
                        deleted ? "delete" : "upsert",
                        ((Number) m.getOrDefault("version", 1L)).longValue(),
                        deleted ? "{}" : gamePayload(m), String.valueOf(m.get("updated_at"))));
            }
            for (var m : Q.list(s, "SELECT id, version, deleted, updated_at FROM favorites WHERE user_id = ? ORDER BY updated_at LIMIT ?", userId, limit)) {
                out.add(new Entry(0, "favorites", String.valueOf(m.get("id")),
                        asDeleted(m.get("deleted")) ? "delete" : "upsert",
                        ((Number) m.getOrDefault("version", 1L)).longValue(),
                        "{}", String.valueOf(m.get("updated_at"))));
            }
            for (var m : Q.list(s, "SELECT id, version, deleted, updated_at, name, color FROM tags WHERE user_id = ? ORDER BY updated_at LIMIT ?", userId, limit)) {
                out.add(new Entry(0, "tags", String.valueOf(m.get("id")),
                        asDeleted(m.get("deleted")) ? "delete" : "upsert",
                        ((Number) m.getOrDefault("version", 1L)).longValue(),
                        tagPayload(m), String.valueOf(m.get("updated_at"))));
            }
            // C1b（目录中心 P5/P7）：game_tags 关联 + 模拟器档案随快照带出
            for (var m : Q.list(s, "SELECT gt.game_id, gt.tag_id, gt.version, gt.deleted, gt.updated_at FROM game_tags gt JOIN tags t ON t.id = gt.tag_id WHERE t.user_id = ? ORDER BY gt.updated_at LIMIT ?", userId, limit)) {
                String gid = String.valueOf(m.get("game_id"));
                String tid = String.valueOf(m.get("tag_id"));
                out.add(new Entry(0, "game_tags", gid + ":" + tid,
                        asDeleted(m.get("deleted")) ? "delete" : "upsert",
                        ((Number) m.getOrDefault("version", 1L)).longValue(),
                        gameTagPayload(gid, tid), String.valueOf(m.get("updated_at"))));
            }
            for (var m : Q.list(s, "SELECT id, name, system_name, os, arch, executable_path, args_template, rom_extensions, launch_mode, version, deleted, updated_at FROM emulator_profiles WHERE user_id = ? ORDER BY updated_at LIMIT ?", userId, limit)) {
                boolean deleted = asDeleted(m.get("deleted"));
                out.add(new Entry(0, "emulator_profiles", String.valueOf(m.get("id")),
                        deleted ? "delete" : "upsert",
                        ((Number) m.getOrDefault("version", 1L)).longValue(),
                        deleted ? "{}" : emuProfilePayload(m), String.valueOf(m.get("updated_at"))));
            }
            return out;
        });
    }

    /// games 快照 payload（C1c：资料六列全量，客户端 upsert_game 直接落库）。
    private static String gamePayload(Map<String, Object> m) {
        var p = new java.util.LinkedHashMap<String, Object>();
        p.put("id", String.valueOf(m.get("id")));
        p.put("title", String.valueOf(m.get("title")));
        p.put("normalizedTitle", String.valueOf(m.get("normalized_title")));
        p.put("summary", m.get("summary") == null ? null : String.valueOf(m.get("summary")));
        p.put("releaseDate", m.get("release_date") == null ? null : String.valueOf(m.get("release_date")));
        p.put("coverUrl", m.get("cover_url") == null ? null : String.valueOf(m.get("cover_url")));
        p.put("rating", m.get("rating") == null ? null : ((Number) m.get("rating")).doubleValue());
        return com.bb_docs.hermitix.server.http.Json.write(p);
    }

    /// game_tags 快照 payload（键为复合，客户端按 payload 落库；id 仅日志用途）。
    private static String gameTagPayload(String gameId, String tagId) {
        var p = new java.util.LinkedHashMap<String, Object>();
        p.put("gameId", gameId);
        p.put("tagId", tagId);
        return com.bb_docs.hermitix.server.http.Json.write(p);
    }

    /// emulator_profiles 快照 payload（P7：平台列 + 启动参数；executable_path 可空）。
    private static String emuProfilePayload(Map<String, Object> m) {
        var p = new java.util.LinkedHashMap<String, Object>();
        p.put("name", String.valueOf(m.get("name")));
        p.put("systemName", String.valueOf(m.get("system_name")));
        p.put("os", String.valueOf(m.get("os")));
        p.put("arch", String.valueOf(m.get("arch")));
        p.put("executablePath", m.get("executable_path") == null ? null : String.valueOf(m.get("executable_path")));
        p.put("argsTemplate", m.get("args_template") == null ? null : String.valueOf(m.get("args_template")));
        p.put("romExtensions", m.get("rom_extensions") == null ? null : String.valueOf(m.get("rom_extensions")));
        p.put("launchMode", m.get("launch_mode") == null ? "direct" : String.valueOf(m.get("launch_mode")));
        return com.bb_docs.hermitix.server.http.Json.write(p);
    }

    /// tags 快照 payload（Map.of 不接受 null → LinkedHashMap 逐字段；color 可空）。
    private static String tagPayload(Map<String, Object> m) {
        var p = new java.util.LinkedHashMap<String, Object>();
        p.put("id", String.valueOf(m.get("id")));
        p.put("name", String.valueOf(m.get("name")));
        p.put("color", m.get("color") == null ? null : String.valueOf(m.get("color")));
        return com.bb_docs.hermitix.server.http.Json.write(p);
    }
}