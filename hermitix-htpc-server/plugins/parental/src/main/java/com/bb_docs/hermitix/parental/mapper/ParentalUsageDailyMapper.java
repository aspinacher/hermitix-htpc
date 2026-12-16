package com.bb_docs.hermitix.parental.mapper;

import com.bb_docs.hermitix.parental.model.ParentalUsageDaily;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDate;
import java.util.List;

/** parental_usage_daily 表读写（uk=child+date+domain；upsert=同键覆盖语义，离线补报重放幂等，分册2 §6.3）。 */
public interface ParentalUsageDailyMapper {

    int insert(ParentalUsageDaily row);

    /** 幂等 upsert：uk 命中即覆盖 seconds/updated_at（客户端为计数权威，服务端是报告镜像）。 */
    int upsert(ParentalUsageDaily row);

    List<ParentalUsageDaily> listByChildAndDateRange(@Param("childUserId") String childUserId,
                                                     @Param("fromDate") LocalDate fromDate,
                                                     @Param("toDate") LocalDate toDate);

    /** 保留期清理（批准提案①：90 天口径；usage_date < cutoff 的行删除，返回行数）。 */
    int deleteOlderThan(@Param("cutoffDate") LocalDate cutoffDate);

    long countAll();
}
