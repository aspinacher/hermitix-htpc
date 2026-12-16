package com.bb_docs.hermitix.parental.mapper;

import com.bb_docs.hermitix.parental.model.ParentalAuditEvent;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/** parental_audit 表读写（追加型审计；B1 只交付数据层，B3 audit 查询端点消费）。 */
public interface ParentalAuditMapper {

    int insert(ParentalAuditEvent event);

    /** 分页（occurred_at 倒序；B3 audit 查询端点口径）。 */
    List<ParentalAuditEvent> listByChild(@Param("childUserId") String childUserId,
                                         @Param("offset") long offset, @Param("limit") int limit);

    long countByChild(@Param("childUserId") String childUserId);

    /** B5 GET /audit 过滤查询：childUserIds null=不过滤儿童（admin 全量）/非 null=IN 过滤（守护人=在管儿童）；
     *  action/from/to null=不过滤。空列表兜底在 store 层（防 IN () 语法错；端点层短路）。occurred_at 倒序 id 倒序。 */
    List<ParentalAuditEvent> listFiltered(@Param("childUserIds") List<String> childUserIds,
                                          @Param("action") String action,
                                          @Param("from") LocalDateTime from,
                                          @Param("to") LocalDateTime to,
                                          @Param("offset") long offset, @Param("limit") int limit);

    long countFiltered(@Param("childUserIds") List<String> childUserIds,
                       @Param("action") String action,
                       @Param("from") LocalDateTime from,
                       @Param("to") LocalDateTime to);

    long countAll();
}
