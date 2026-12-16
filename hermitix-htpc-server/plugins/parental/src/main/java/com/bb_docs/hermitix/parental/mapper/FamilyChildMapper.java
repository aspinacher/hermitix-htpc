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
}
