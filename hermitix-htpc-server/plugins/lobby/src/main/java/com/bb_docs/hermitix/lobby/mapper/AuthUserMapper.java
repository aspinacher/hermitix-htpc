package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.AuthUserRow;

import java.util.List;

/**
 * auth 用户目录兼容读 mapper（GET /api/admin/users 过渡实现；读 hermitix_server schema）。
 * 过渡期直读 auth-plugin 身份底座表：AuthService SPI 尚无 listUsers，P2 增加后改走 SPI 并删除本 mapper。
 */
public interface AuthUserMapper {

    List<AuthUserRow> selectAll();
}
