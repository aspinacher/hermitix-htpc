package com.bb_docs.hermitix.audit.mapper;

import com.bb_docs.hermitix.audit.model.AuditEvent;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** audit_events 读写（resultType + 列别名，记录型模型无 setter）。 */
public interface AuditEventMapper {

    int insert(AuditEvent event);

    List<AuditEvent> selectPage(@Param("offset") long offset, @Param("limit") int limit);

    long count();
}
