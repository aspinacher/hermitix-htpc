package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.RememberToken;
import org.apache.ibatis.annotations.Delete;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;
import org.apache.ibatis.annotations.Update;

import java.time.LocalDateTime;

public interface RememberTokenMapper {

    @Select("SELECT * FROM sys_remember_token WHERE selector = #{selector}")
    RememberToken findBySelector(@Param("selector") String selector);

    @Select("SELECT * FROM sys_remember_token WHERE user_id = #{userId} AND expires_at > NOW()")
    RememberToken findValidByUserId(@Param("userId") String userId);

    @Insert("INSERT INTO sys_remember_token (id, user_id, selector, validator, expires_at, created_at) "
            + "VALUES (#{id}, #{userId}, #{selector}, #{validator}, #{expiresAt}, #{createdAt})")
    int insert(RememberToken token);

    @Delete("DELETE FROM sys_remember_token WHERE selector = #{selector}")
    int deleteBySelector(@Param("selector") String selector);

    @Delete("DELETE FROM sys_remember_token WHERE user_id = #{userId}")
    int deleteByUserId(@Param("userId") String userId);

    @Delete("DELETE FROM sys_remember_token WHERE expires_at < NOW()")
    int deleteExpired();

    @Update("UPDATE sys_remember_token SET expires_at = #{expiresAt} WHERE selector = #{selector}")
    int extendExpiry(@Param("selector") String selector, @Param("expiresAt") LocalDateTime expiresAt);
}