package com.bb_docs.hermitix.parental.mapper;

import com.bb_docs.hermitix.parental.model.FamilyChild;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/** family_child 表读写（形态对齐 learn/notification mapper 惯例；列别名 XML）。 */
public interface FamilyChildMapper {

    int insert(FamilyChild row);

    /** active 关联（child+guardian 双条件——守护人数据范围判定）。 */
    FamilyChild findActive(@Param("childUserId") String childUserId, @Param("guardianUserId") String guardianUserId);

    FamilyChild findByChild(@Param("childUserId") String childUserId);

    /** 守护人在管儿童列表（status=active；guardian 列表端点数据范围）。 */
    List<FamilyChild> listActiveByGuardian(@Param("guardianUserId") String guardianUserId);

    int updateStatus(@Param("id") String id, @Param("status") String status, @Param("updatedAt") LocalDateTime updatedAt);

    long countAll();

    /** 重新关联（revoked → active + 守护人变更；B3 POST /family-children 再关联语义，uk=child 行必已存在）。 */
    int reactivate(@Param("id") String id, @Param("guardianUserId") String guardianUserId,
                   @Param("updatedAt") LocalDateTime updatedAt);

    /** 全部关联（B3 GET /family-children admin 全量；按 child_user_id 序）。 */
    List<FamilyChild> listAll();

    /** 某守护人全部关联（不限 status；B3 GET /family-children 守护人视图）。 */
    List<FamilyChild> listByGuardian(@Param("guardianUserId") String guardianUserId);
}
