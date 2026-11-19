package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// 刷新令牌（轮换）。
public final class RefreshTokens {
    private RefreshTokens() {}

    public static void insert(String id, String userId, String deviceId, String token, String expiresAt) {
        Db.inTx(s -> {
            Q.exec(s, "INSERT INTO refresh_tokens(id, user_id, device_id, token_hash, expires_at, revoked, created_at) VALUES(?,?,?,?,?,0,NOW(6))",
                    id, userId, deviceId, Devices.sha256(token), expiresAt);
            return null;
        });
    }

    public static Map<String, Object> findByHash(String hash) {
        return Db.inTx(s -> Q.one(s, "SELECT id, user_id, device_id, token_hash, revoked, expires_at FROM refresh_tokens WHERE token_hash = ?", hash));
    }

    public static void revoke(String id) {
        Db.inTx(s -> {
            Q.exec(s, "UPDATE refresh_tokens SET revoked = 1 WHERE id = ?", id);
            return null;
        });
    }

    /// 管理员禁用/重置密码：吊销该用户全部刷新令牌。
    public static void revokeAllForUser(String userId) {
        Db.inTx(s -> { Q.exec(s, "UPDATE refresh_tokens SET revoked = 1 WHERE user_id = ?", userId); return null; });
    }

    public static void revokeAllForDevice(String deviceId) {
        Db.inTx(s -> {
            Q.exec(s, "UPDATE refresh_tokens SET revoked = 1 WHERE device_id = ?", deviceId);
            return null;
        });
    }
}