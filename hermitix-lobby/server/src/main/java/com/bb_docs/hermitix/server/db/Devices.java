package com.bb_docs.hermitix.server.db;

import java.util.List;
import java.util.Map;

/// 设备表 + 刷新令牌哈希工具。
public final class Devices {
    private Devices() {}

    public record DeviceRow(String id, String userId, String name, boolean revoked) {}

    public static String create(String userId, String name) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s,
                "SELECT id FROM devices WHERE user_id = ? AND name = ?", userId, name);
            if (row != null) return String.valueOf(row.get("id"));
            String id = java.util.UUID.randomUUID().toString();
            Q.exec(s, "INSERT INTO devices(id, user_id, name, platform, created_at) VALUES(?, ?, ?, 'desktop', NOW(6))",
                id, userId, name);
            return id;
        });
    }

    public static void revoke(String userId, String deviceId) {
        Db.inTx(s -> { Q.exec(s, "UPDATE devices SET revoked = 1 WHERE id = ? AND user_id = ?", deviceId, userId); return null; });
    }

    public static List<DeviceRow> list(String userId) {
        return Db.inTx(s -> {
            var rows = Q.list(s, "SELECT id, user_id, name, revoked FROM devices WHERE user_id = ? ORDER BY created_at DESC", userId);
            var out = new java.util.ArrayList<DeviceRow>();
            for (var m : rows) {
                out.add(new DeviceRow(String.valueOf(m.get("id")), String.valueOf(m.get("user_id")),
                        String.valueOf(m.get("name")), Boolean.TRUE.equals(m.get("revoked"))));
            }
            return out;
        });
    }

    public static boolean revoked(String deviceId) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT revoked FROM devices WHERE id = ?", deviceId);
            if (row == null) return true;
            return ((Number) row.getOrDefault("revoked", 0)).intValue() == 1;
        });
    }

    public static String sha256(String token) {
        try {
            var md = java.security.MessageDigest.getInstance("SHA-256");
            var bytes = md.digest(token.getBytes(java.nio.charset.StandardCharsets.UTF_8));
            var sb = new StringBuilder();
            for (byte b : bytes) sb.append(String.format("%02x", b));
            return sb.toString();
        } catch (Exception e) {
            throw new IllegalStateException(e);
        }
    }
}
