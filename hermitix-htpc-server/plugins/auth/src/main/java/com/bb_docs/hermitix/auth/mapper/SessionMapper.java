package com.bb_docs.hermitix.auth.mapper;

import com.bb_docs.hermitix.auth.model.SessionRow;
import org.apache.ibatis.annotations.Param;

import java.time.Instant;
import java.util.List;

/** sessions：refresh 令牌封装 + 单次轮换 + 吊销（FP-C11/C14）。 */
public interface SessionMapper {

    int insertSession(@Param("id") String id,
                      @Param("userId") long userId,
                      @Param("device") String device,
                      @Param("accessJti") String accessJti,
                      @Param("refreshJti") String refreshJti,
                      @Param("refreshHash") String refreshHash,
                      @Param("expiresAt") Instant expiresAt);

    SessionRow selectById(@Param("id") String id);

    /** 按 refresh 散列取有效会话（revoked_at IS NULL）。 */
    SessionRow selectByRefreshHash(@Param("refreshHash") String refreshHash);

    List<SessionRow> selectByUserId(@Param("userId") long userId);

    /**
     * 单次轮换：仅当 refresh_hash 仍匹配且未吊销才更新（并发下旧 refresh 重复使用必然 rowCount=0）。
     * 返回受影响行数；0 表示 refresh 已被使用/已吊销。
     */
    int rotateRefresh(@Param("id") String id,
                      @Param("oldRefreshHash") String oldRefreshHash,
                      @Param("accessJti") String accessJti,
                      @Param("refreshJti") String refreshJti,
                      @Param("refreshHash") String refreshHash,
                      @Param("expiresAt") Instant expiresAt);

    int revokeById(@Param("id") String id);

    int revokeByUserId(@Param("userId") long userId);

    int revokeByIdAndUser(@Param("id") String id, @Param("userId") long userId);
}
