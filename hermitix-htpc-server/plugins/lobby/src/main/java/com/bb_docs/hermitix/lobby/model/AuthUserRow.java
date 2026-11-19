package com.bb_docs.hermitix.lobby.model;

import java.time.Instant;

/**
 * auth 用户目录兼容读模型（GET /api/admin/users 过渡实现）。
 * 读 hermitix_server.users + user_roles（auth-plugin 身份底座）；AuthService SPI 增加 listUsers 后改走 SPI（P2 清理）。
 */
public record AuthUserRow(
        long id,
        String username,
        String email,
        String displayName,
        String status,
        Instant createdAt,
        String role) {
}
