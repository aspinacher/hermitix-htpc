package com.bb_docs.hermitix.server.api.security;

import java.util.Set;

/** 已认证主体（JWT 校验成果，ScopedValue 线程内传递，见 01 §11）。 */
public record Principal(String userId, String username, Set<String> roles, Set<String> permissions, String deviceId) {

    public boolean hasRole(String role) {
        return roles.contains(role);
    }

    public boolean hasPermission(String permission) {
        return permissions.contains(permission);
    }
}
