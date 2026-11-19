package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.auth.mapper.AuthPairMapper;
import com.bb_docs.hermitix.auth.mapper.RememberTokenMapper;
import com.bb_docs.hermitix.auth.mapper.RevokedTokenMapper;
import com.bb_docs.hermitix.auth.mapper.SessionMapper;
import com.bb_docs.hermitix.auth.mapper.UserCredentialMapper;
import com.bb_docs.hermitix.auth.mapper.UserMapper;
import com.bb_docs.hermitix.auth.mapper.UserPermissionMapper;
import com.bb_docs.hermitix.auth.mapper.UserRoleMapper;

import java.util.List;

/** 本插件全部 mapper 清单：registerMappers + assertMappersRegistered（FP-C34 / media M-2 教训前置）。 */
public final class AuthMappers {

    private AuthMappers() {
    }

    public static List<Class<?>> all() {
        return List.of(
                UserMapper.class,
                UserCredentialMapper.class,
                UserRoleMapper.class,
                UserPermissionMapper.class,
                SessionMapper.class,
                RevokedTokenMapper.class,
                AuthPairMapper.class,
                RememberTokenMapper.class);
    }
}
