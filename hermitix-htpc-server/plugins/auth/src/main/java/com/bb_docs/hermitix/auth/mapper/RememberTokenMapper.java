package com.bb_docs.hermitix.auth.mapper;

import com.bb_docs.hermitix.auth.model.RememberRow;
import org.apache.ibatis.annotations.Param;

import java.time.Instant;

/** remember_tokens：selector:validator 双要素，30 天滑动（FP-C13）。 */
public interface RememberTokenMapper {

    int insertToken(@Param("selector") String selector, @Param("validatorHash") String validatorHash,
                    @Param("userId") long userId, @Param("expiresAt") Instant expiresAt);

    RememberRow selectBySelector(@Param("selector") String selector);

    /** 原子消费指定 selector+validator；并发轮换时仅一个请求能返回 1。 */
    int deleteBySelector(@Param("selector") String selector, @Param("validatorHash") String validatorHash);

    int deleteByUserId(@Param("userId") long userId);
}
