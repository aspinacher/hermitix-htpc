package com.bb_docs.hermitix.parental.mapper;

import com.bb_docs.hermitix.parental.model.ParentalAuditEvent;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** parental_audit 表读写（追加型审计；B1 只交付数据层，B3 audit 查询端点消费）。 */
public interface ParentalAuditMapper {

    int insert(ParentalAuditEvent event);

    /** 分页（occurred_at 倒序；B3 audit 查询端点口径）。 */
    List<ParentalAuditEvent> listByChild(@Param("childUserId") String childUserId,
                                         @Param("offset") long offset, @Param("limit") int limit);

    long countByChild(@Param("childUserId") String childUserId);

    long countAll();
}
