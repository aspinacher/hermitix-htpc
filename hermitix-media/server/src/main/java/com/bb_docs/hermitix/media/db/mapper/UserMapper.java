package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.User;
import org.apache.ibatis.annotations.Delete;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;
import org.apache.ibatis.annotations.Update;

public interface UserMapper {

    @Select("SELECT * FROM sys_user WHERE username = #{username}")
    User findByUsername(@Param("username") String username);

    @Select("SELECT * FROM sys_user WHERE id = #{id}")
    User findById(@Param("id") String id);

    @Select("SELECT * FROM sys_user WHERE email = #{email}")
    User findByEmail(@Param("email") String email);

    @Insert("INSERT INTO sys_user (id, username, password_hash, email, created_at, updated_at) "
            + "VALUES (#{id}, #{username}, #{passwordHash}, #{email}, #{createdAt}, #{updatedAt})")
    int insert(User user);

    @Update("UPDATE sys_user SET password_hash = #{passwordHash}, email = #{email}, updated_at = #{updatedAt} WHERE id = #{id}")
    int updatePassword(User user);

    @Delete("DELETE FROM sys_user WHERE id = #{id}")
    int deleteById(@Param("id") String id);
}