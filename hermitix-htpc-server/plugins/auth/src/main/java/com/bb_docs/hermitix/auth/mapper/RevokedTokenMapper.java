package com.bb_docs.hermitix.auth.mapper;

import org.apache.ibatis.annotations.Param;

import java.time.Instant;

/** revoked_tokens：JWT 撤销表（jti 级）。 */
public interface RevokedTokenMapper {

    int insertRevoked(@Param("jti") String jti, @Param("userId") long userId, @Param("expiresAt") Instant expiresAt);

    boolean existsByJti(@Param("jti") String jti);

    long countRevoked();
}
