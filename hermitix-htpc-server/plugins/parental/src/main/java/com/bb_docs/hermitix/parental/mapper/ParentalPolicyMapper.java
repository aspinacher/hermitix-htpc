package com.bb_docs.hermitix.parental.mapper;

import com.bb_docs.hermitix.parental.model.ParentalPolicy;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/** parental_policy 表读写（PK=child_user_id；upsert=策略全量字段幂等落库，rev 由 store 层计算传入）。 */
public interface ParentalPolicyMapper {

    int insert(ParentalPolicy policy);

    /** 幂等 upsert：仅策略字段（enabled/限额/时段窗/域/分级）+rev+updated_at；不触碰 pin_* 四列。 */
    int upsert(ParentalPolicy policy);

    ParentalPolicy findByChild(@Param("childUserId") String childUserId);

    /** 按儿童 id 集合批量取（guardian 列表范围；空集合由调用方短路）。 */
    List<ParentalPolicy> listByChildUserIds(@Param("childUserIds") List<String> childUserIds);

    List<ParentalPolicy> listAll();

    int deleteByChild(@Param("childUserId") String childUserId);

    /** 设/改/重置 PIN：hash+pin_updated_at 写入，限流态归零（pin_fail_count=0/pin_locked_until=NULL）。 */
    int updatePin(@Param("childUserId") String childUserId, @Param("pinHash") String pinHash,
                 @Param("pinUpdatedAt") LocalDateTime pinUpdatedAt, @Param("updatedAt") LocalDateTime updatedAt);

    /** PIN 限流态落库（批准提案③：失败计数/锁定截止；多实例安全，分册1 §2.3）。 */
    int updatePinRate(@Param("childUserId") String childUserId, @Param("pinFailCount") Integer pinFailCount,
                      @Param("pinLockedUntil") LocalDateTime pinLockedUntil, @Param("updatedAt") LocalDateTime updatedAt);

    long countAll();
}
