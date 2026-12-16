package com.bb_docs.hermitix.server.api.spi;

import java.time.LocalDate;
import java.util.List;
import java.util.Map;

/**
 * 家长治理 SPI（parental-plugin 实现；LRN-10/20 督导投影设计分册1 §6，2026-12-16 终稿）。
 *
 * <p>薄接口=服务端过滤所需最小集：LRN-20 课程适龄过滤（kid 画像识别 + 分级 cap + content_rating 查询面）
 * 与 LRN-10 督导范围/时长（managesChild/listManagedChildIds/listDomainUsage，L2 批消费）。
 * 实现为 ParentalStore 薄委托（family_child/parental_policy/content_rating/parental_usage_daily，无新表）。
 * fail-open 语义由消费方承载（分册1 §4：未分级/无策略行/maxAgeRating=null/enabled=false 均不过滤，
 * 批准提案②/G6 误拦截 0）；本 SPI 只如实返回数据面（无策略/未启用一律 null=不过滤）。</p>
 */
public interface ParentalGovernance {

    /** 请求者是否在管儿童（family_child active 行 child_user_id=本人，守护人任意；LRN-20 kid 画像识别）。 */
    boolean isManagedChild(String userId);

    /** 守护人范围：guardianUserId 是否 childUserId 的 active 守护人（G16；LRN-10 范围判定）。 */
    boolean managesChild(String guardianUserId, String childUserId);

    /** 守护人在管儿童列表（family_child active；LRN-10 G16 范围）。 */
    List<String> listManagedChildIds(String guardianUserId);

    /**
     * 儿童允许的最高分级（LRN-20 过滤判定单点，分册1 §4 helper 数据面）：
     * 治理 enabled=1 时返回策略 maxAgeRating（可 null=不限）；无策略行/enabled≠1 → null（=不过滤，fail-open）。
     */
    Integer effectiveChildAgeCap(String childUserId);

    /**
     * 域分级全量映射（content_rating(domain)：itemId→ageRating；LRN-20 服务端过滤分级查询面）。
     * 未分级=无行=不在映射=可见（fail-open，批准提案②）；domain=null → 全域。
     */
    Map<String, Integer> ageRatings(String domain);

    /** 域级使用时长行（LRN-10 时长口径；from/to 含端点；domain=null → 不过滤域；批准提案①仅域级秒数）。 */
    List<DomainUsageDaily> listDomainUsage(String childUserId, String domain, LocalDate from, LocalDate to);
}
