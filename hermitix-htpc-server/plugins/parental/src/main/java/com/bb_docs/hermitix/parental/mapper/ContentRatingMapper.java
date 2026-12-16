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
}
