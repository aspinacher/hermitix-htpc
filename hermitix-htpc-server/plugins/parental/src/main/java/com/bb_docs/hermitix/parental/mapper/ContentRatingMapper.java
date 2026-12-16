package com.bb_docs.hermitix.parental.mapper;

import com.bb_docs.hermitix.parental.model.ContentRating;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** content_rating 表读写（uk=domain+item_id；B1 只交付数据层，B3 分级端点消费）。 */
public interface ContentRatingMapper {

    int insert(ContentRating row);

    /** 幂等 upsert：uk 命中即更新 age_rating/updated_by/rev/updated_at（learn EnrollmentMapper 同型）。 */
    int upsert(ContentRating row);

    ContentRating findByDomainAndItem(@Param("domain") String domain, @Param("itemId") String itemId);

    List<ContentRating> listByDomain(@Param("domain") String domain);

    int deleteByDomainAndItem(@Param("domain") String domain, @Param("itemId") String itemId);

    long countAll();

    /** 分页查询（B3 GET /ratings）：domain=null 全域（跨域注册表无 per-child 数据范围；顺序稳定 domain,item_id）。 */
    List<ContentRating> listPaged(@Param("domain") String domain,
                                  @Param("offset") long offset, @Param("limit") int limit);

    long countPaged(@Param("domain") String domain);

    /** B5 GET /ratings/export 全量（domain=null 全域；顺序稳定 domain,item_id；客户端本地过滤数据面）。 */
    List<ContentRating> listForExport(@Param("domain") String domain);

    /** B5 增量导出：rev>sinceRev 或 rev=0（新建未更新条目；超集口径，客户端幂等应用——会话内新增分级亦可见）。 */
    List<ContentRating> listIncrementalForExport(@Param("domain") String domain,
                                                  @Param("sinceRev") int sinceRev);

    /** B5 导出水位：范围内 max rev（COALESCE 0；客户端作下次增量 sinceRev 基准，按域口径）。 */
    long maxRev(@Param("domain") String domain);
}
