package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.server.api.spi.DomainUsageDaily;
import com.bb_docs.hermitix.server.api.spi.ParentalGovernance;

import java.time.LocalDate;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * 测试用 ParentalGovernance 桩（LRN-20 实施批）：内存治理面，数据口径与 parental-plugin
 * ParentalGovernanceService 对齐——managedChild(userId, cap) 直接建模 effectiveChildAgeCap 的终值
 * （cap=null 收敛无策略行/maxAgeRating=null/enabled=false 三种不过滤口径，三者在 parental 模块 H2
 * 分别实证；本桩只测 learn 端点三门禁/fail-open 语义）。真实实现的同源数据面由 parental 侧 H2 覆盖
 * （同 content_rating 表/同 mapper），跨插件端到端同源=dev01 待验证项。
 */
final class LearnTestParentalGovernance implements ParentalGovernance {

    private final Set<String> managedChildren = new HashSet<>();
    private final Map<String, Integer> effectiveCaps = new HashMap<>();
    private final Map<String, Map<String, Integer>> domainRatings = new HashMap<>();
    private boolean broken;

    /** 建模在管儿童 + effectiveChildAgeCap 终值（null=不过滤：无策略/未启用/不限三口径收敛点）。 */
    LearnTestParentalGovernance managedChild(String userId, Integer effectiveCap) {
        managedChildren.add(userId);
        effectiveCaps.put(userId, effectiveCap);
        return this;
    }

    /** 建模 content_rating 行（domain→itemId→ageRating；未分级=无行）。 */
    LearnTestParentalGovernance rating(String domain, String itemId, int ageRating) {
        domainRatings.computeIfAbsent(domain, key -> new HashMap<>()).put(itemId, ageRating);
        return this;
    }

    /** SPI 运行期异常建模（防御 fail-open 断言用；硬依赖下不应发生）。 */
    LearnTestParentalGovernance broken() {
        this.broken = true;
        return this;
    }

    @Override
    public boolean isManagedChild(String userId) {
        if (broken) {
            throw new IllegalStateException("stub: 治理服务不可用");
        }
        return userId != null && managedChildren.contains(userId);
    }

    @Override
    public boolean managesChild(String guardianUserId, String childUserId) {
        return childUserId != null && managedChildren.contains(childUserId);
    }

    @Override
    public List<String> listManagedChildIds(String guardianUserId) {
        return List.copyOf(managedChildren);
    }

    @Override
    public Integer effectiveChildAgeCap(String childUserId) {
        if (broken) {
            throw new IllegalStateException("stub: 治理服务不可用");
        }
        return childUserId == null ? null : effectiveCaps.get(childUserId);
    }

    @Override
    public Map<String, Integer> ageRatings(String domain) {
        if (broken) {
            throw new IllegalStateException("stub: 治理服务不可用");
        }
        if (domain == null) {
            Map<String, Integer> merged = new HashMap<>();
            domainRatings.values().forEach(merged::putAll);
            return merged;
        }
        return Map.copyOf(domainRatings.getOrDefault(domain, Map.of()));
    }

    @Override
    public List<DomainUsageDaily> listDomainUsage(String childUserId, String domain, LocalDate from, LocalDate to) {
        return List.of(); // L1 课程过滤不消费时长面（LRN-10 L2 批）
    }
}
