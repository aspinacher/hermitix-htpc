package com.bb_docs.hermitix.auth.mapper;

import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 用户生效权限集合（user_roles ∩ role_permissions）。 */
public interface UserPermissionMapper {

    List<String> selectPermissionNamesByUserId(@Param("userId") long userId);
}
