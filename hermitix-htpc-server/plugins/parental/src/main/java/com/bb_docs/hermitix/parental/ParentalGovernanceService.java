package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.model.ContentRating;
import com.bb_docs.hermitix.parental.model.FamilyChild;
import com.bb_docs.hermitix.parental.model.ParentalPolicy;
import com.bb_docs.hermitix.server.api.spi.DomainUsageDaily;
import com.bb_docs.hermitix.server.api.spi.ParentalGovernance;

import java.time.LocalDate;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * ParentalGovernance 薄实现（LRN-10/20 分册1 §6）：委托 ParentalStore 既有查询面
 * （FamilyChildMapper.findActive/findByChild + ParentalStore.listManagedChildIds/getPolicy/listUsage +
 * ContentRatingMapper.listByDomain），无新表/无新迁移/无新 SQL。
 *
 * <p>fail-open 数据面口径（分册1 §4，批准提案②/G6 误拦截 0）：effectiveChildAgeCap 无策略行/enabled≠1 → null；
 * enabled=1 → maxAgeRating（可 null=不限）。拦截判定（ageRating>cap）由消费方 learn 侧承载。</p>
 */
final class ParentalGovernanceService implements ParentalGovernance {

    private final ParentalStore store;

    ParentalGovernanceService(ParentalStore store) {
        this.store = store;
    }

    @Override
    public boolean isManagedChild(String userId) {
        if (userId == null || userId.isBlank()) {
            return false;
        }
        // uk=child_user_id：一儿童至多一行；守护人任意（分册1 §1：请求者是儿童 ⇔ active 行存在）
        FamilyChild row = store.findLinkByChild(userId);
        return row != null && "active".equals(row.getStatus());
    }

    @Override
    public boolean managesChild(String guardianUserId, String childUserId) {
        if (guardianUserId == null || childUserId == null) {
            return false;
        }
        return store.isManagedBy(childUserId, guardianUserId);
    }

    @Override
    public List<String> listManagedChildIds(String guardianUserId) {
        if (guardianUserId == null || guardianUserId.isBlank()) {
            return List.of();
        }
        return store.listManagedChildIds(guardianUserId);
    }

    @Override
    public Integer effectiveChildAgeCap(String childUserId) {
        if (childUserId == null || childUserId.isBlank()) {
            return null;
        }
        ParentalPolicy policy = store.getPolicy(childUserId);
        if (policy == null || policy.getEnabled() == null || policy.getEnabled() != 1) {
            return null; // 无策略行（Q9 默认 enabled=false）或未启用 → 不过滤（fail-open）
        }
        return policy.getMaxAgeRating(); // null=不限（分册1 §3.3 显式 null 语义）
    }

    @Override
    public Map<String, Integer> ageRatings(String domain) {
        Map<String, Integer> out = new LinkedHashMap<>();
        List<ContentRating> rows = domain == null
                ? store.listRatingsForExport(null)
                : store.listRatingsByDomain(domain);
        for (ContentRating row : rows) {
            if (row.getAgeRating() != null) {
                out.put(row.getItemId(), row.getAgeRating());
            }
        }
        return out;
    }

    @Override
    public List<DomainUsageDaily> listDomainUsage(String childUserId, String domain, LocalDate from, LocalDate to) {
        if (childUserId == null || childUserId.isBlank()) {
            return List.of();
        }
        return store.listUsage(childUserId, from, to).stream()
                .filter(row -> domain == null || domain.equals(row.getDomain()))
                .map(row -> new DomainUsageDaily(row.getUsageDate(),
                        row.getSeconds() == null ? 0 : row.getSeconds()))
                .toList();
    }
}
