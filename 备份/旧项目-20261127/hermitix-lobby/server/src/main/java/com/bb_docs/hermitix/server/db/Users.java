package com.bb_docs.hermitix.server.db;

import java.util.List;
import java.util.Map;

/// 用户表访问（username 为登录凭据；email 仅用于重置密码）。
public final class Users {
    private Users() {}

    public record UserRow(String id, String username, String email, String passwordHash,
                          String displayName, String role, boolean disabled, String createdAt) {}

    /// 包级可见便于单测映射断言；行 Map 来自 Q（小写列名）。
    static UserRow mapRow(Map<String, Object> m) {
        return new UserRow(
                String.valueOf(m.get("id")),
                String.valueOf(m.get("username")),
                m.get("email") == null ? null : String.valueOf(m.get("email")),
                String.valueOf(m.get("password_hash")),
                m.get("display_name") == null ? "" : String.valueOf(m.get("display_name")),
                m.get("role") == null ? "user" : String.valueOf(m.get("role")),
                asBool(m.get("disabled")),
                String.valueOf(m.get("created_at")));
    }

    private static boolean asBool(Object v) {
        if (v == null) return false;
        if (v instanceof Boolean b) return b;
        return "true".equals(String.valueOf(v)) || "1".equals(String.valueOf(v));
    }

    private static final String COLS = "id, username, email, password_hash, display_name, role, disabled, created_at";

    public static UserRow findByUsername(String username) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT " + COLS + " FROM users WHERE username = ?", username);
            return row == null ? null : mapRow(row);
        });
    }

    /// 兼容期：老客户端按 email 登录。
    public static UserRow findByEmail(String email) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT " + COLS + " FROM users WHERE email = ?", email);
            return row == null ? null : mapRow(row);
        });
    }

    public static UserRow findById(String id) {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT " + COLS + " FROM users WHERE id = ?", id);
            return row == null ? null : mapRow(row);
        });
    }

    public static boolean usernameTaken(String username) {
        return Db.inTx(s -> Q.one(s, "SELECT id FROM users WHERE username = ?", username) != null);
    }

    public static long count() {
        return Db.inTx(s -> {
            Map<String, Object> row = Q.one(s, "SELECT COUNT(*) AS c FROM users");
            return ((Number) row.get("c")).longValue();
        });
    }

    /// 注册插入（email 可空）。
    public static void insert(String id, String username, String email, String hash, String displayName, String role) {
        Db.inTx(s -> {
            Q.exec(s, "INSERT INTO users(id, username, email, password_hash, display_name, role, created_at) VALUES(?, ?, ?, ?, ?, ?, NOW(6))",
                id, username, email, hash, displayName, role);
            return null;
        });
    }

    public static List<UserRow> listAll() {
        return Db.inTx(s -> {
            var rows = Q.list(s, "SELECT " + COLS + " FROM users ORDER BY created_at");
            var out = new java.util.ArrayList<UserRow>();
            for (var m : rows) out.add(mapRow(m));
            return out;
        });
    }

    /// 管理员：改角色（admin/user）。
    public static void updateRole(String id, String role) {
        Db.inTx(s -> { Q.exec(s, "UPDATE users SET role = ? WHERE id = ?", role, id); return null; });
    }

    /// 管理员：禁用/启用。
    public static void setDisabled(String id, boolean disabled) {
        Db.inTx(s -> { Q.exec(s, "UPDATE users SET disabled = ? WHERE id = ?", disabled ? 1 : 0, id); return null; });
    }

    /// 管理员：重置密码哈希（临时密码由调用方生成并一次性回传）。
    public static void updatePasswordHash(String id, String newHash) {
        Db.inTx(s -> { Q.exec(s, "UPDATE users SET password_hash = ? WHERE id = ?", newHash, id); return null; });
    }
}
