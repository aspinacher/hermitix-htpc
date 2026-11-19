package com.bb_docs.hermitix.auth.mapper;

import com.bb_docs.hermitix.auth.model.PairRow;
import org.apache.ibatis.annotations.Param;

import java.time.Instant;

/** auth_pairs：扫码配对（FP-C12）。 */
public interface AuthPairMapper {

    int insertPair(@Param("id") String id, @Param("expiresAt") Instant expiresAt);

    PairRow selectById(@Param("id") String id);

    /** CAS：仅 pending 可绑定（并发/重复绑定第二次 rowCount=0）。 */
    int markBound(@Param("id") String id, @Param("boundUserId") long boundUserId);

    int storeTokens(@Param("id") String id, @Param("accessToken") String accessToken, @Param("refreshToken") String refreshToken);

    int markExpired(@Param("id") String id);
}
