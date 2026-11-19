package com.bb_docs.hermitix.auth.mapper;

import org.apache.ibatis.annotations.Param;

import java.util.List;

/** user_roles：用户 ←→ 角色（FP-C15 RBAC）。 */
public interface UserRoleMapper {

    List<String> selectRoleNamesByUserId(@Param("userId") long userId);

    int addRole(@Param("userId") long userId, @Param("role") String role);

    int deleteRole(@Param("userId") long userId, @Param("role") String role);

    int deleteAllRoles(@Param("userId") long userId);

    boolean existsRole(@Param("role") String role);
}
