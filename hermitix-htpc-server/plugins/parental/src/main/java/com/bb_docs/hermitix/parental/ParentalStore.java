package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.mapper.ContentRatingMapper;
import com.bb_docs.hermitix.parental.mapper.FamilyChildMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalAuditMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalPolicyMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalUsageDailyMapper;
import com.bb_docs.hermitix.parental.model.ContentRating;
import com.bb_docs.hermitix.parental.model.FamilyChild;
import com.bb_docs.hermitix.parental.model.ParentalAuditEvent;
import com.bb_docs.hermitix.parental.model.ParentalPolicy;
import com.bb_docs.hermitix.parental.model.ParentalUsageDaily;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
/**
 * parental-plugin 业务核心（B1 数据模型 + B2 治理语义 + B3 分级/使用/family_child 管理语义）。

 * <p>职责：策略 upsert（rev 递增 + pin_* 列保护）、PIN 设/校验/限流（批准提案③：3 次冷却 30s/5 次锁定 5min，
 * 状态落库多实例安全）、治理审计留痕、使用聚合 upsert 与 90 天保留期清理（批准提案①）。
 * 端点层负责 HTTP 语义（401/403/404/422/429 映射）与管理范围（G16）判定；本层抛 ApiException 的场合
 * 仅限资源不存在（404）与 PIN 限流（429）/校验失败（403）/未设 PIN（422）。</p>
 */
final class ParentalStore {

    private static final Logger LOG = LoggerFactory.getLogger(ParentalStore.class);
    private static final ObjectMapper JSON = new ObjectMapper();

    /** PIN 限流常量（批准提案③；00-摘要卷2:99）。 */
    static final int PIN_COOLDOWN_FAILURES = 3;
    static final int PIN_COOLDOWN_SECONDS = 30;
    static final int PIN_LOCK_FAILURES = 5;
    static final int PIN_LOCK_MINUTES = 5;

    /** PIN 延长默认分钟（SC-06 步5 恰 30min 不漂移，R2:95）。 */
    static final int DEFAULT_EXTENSION_MINUTES = 30;

    /** 策略写入草稿（端点层校验后的类型化值；windowsJson/allowedDomainsJson 为紧凑 JSON 或 null）。 */
    record PolicyDraft(boolean enabled, int dailyLimitMinutes, int extensionMinutes,
                       String windowsJson, String allowedDomainsJson, Integer maxAgeRating) {
    }

    /** PIN 校验成果（成功发放 grant；分册1 §3.3）。 */
    record VerifyOutcome(String grantType, int minutes, LocalDateTime validUntil) {
    }

    private final DataAccess data;
    private final ParentalConfig config;

    ParentalStore(DataAccess data, ParentalConfig config) {
        this.data = data;
        this.config = config == null ? ParentalConfig.empty() : config;
    }

    // ---------------------------------------------------------------- family_child（守护人范围）

    /** active 守护关系（非 null=在管）；G16 判定数据源（分册1 §2.4：守护人判定=family_child active）。 */
    boolean isManagedBy(String childUserId, String guardianUserId) {
        return data.mapper(FamilyChildMapper.class).findActive(childUserId, guardianUserId) != null;
    }

    List<String> listManagedChildIds(String guardianUserId) {
        return data.mapper(FamilyChildMapper.class).listActiveByGuardian(guardianUserId).stream()
                .map(row -> row.getChildUserId())
                .toList();
    }

    /** B3 family_child 管理（设计补强，B1 偏差#7：关联行原须 admin 指派——补建联/解联端点可用性缺口）。 */
    FamilyChild findLinkByChild(String childUserId) {
        return data.mapper(FamilyChildMapper.class).findByChild(childUserId);
    }

    /** 新建 active 关联（uk=child_user_id：调用方（端点层）先查既有行定 409/幂等/再关联语义）。审计 family_child_add。 */
    void addFamilyLink(String guardianUserId, String childUserId, LocalDateTime now) {
        FamilyChild row = new FamilyChild();
        row.setId(UUID.randomUUID().toString());
        row.setGuardianUserId(guardianUserId);
        row.setChildUserId(childUserId);
        row.setStatus("active");
        row.setCreatedAt(now);
        row.setUpdatedAt(now);
        data.mapper(FamilyChildMapper.class).insert(row);
        recordAudit(childUserId, guardianUserId, "family_child_add",
                detail(Map.of("childUserId", childUserId, "guardianUserId", guardianUserId)), now);
    }

    /** 再关联：revoked → active（守护人可变更=重指派场景）。审计 family_child_add（再关联同留痕）。 */
    void reactivateFamilyLink(String id, String childUserId, String guardianUserId, LocalDateTime now) {
        data.mapper(FamilyChildMapper.class).reactivate(id, guardianUserId, now);
        recordAudit(childUserId, guardianUserId, "family_child_add",
                detail(Map.of("childUserId", childUserId, "guardianUserId", guardianUserId, "reactivated", true)), now);
    }

    /** 解关联=revoked（软删：保留行供审计与再关联；审计 family_child_revoke）。 */
    void revokeFamilyLink(String id, String childUserId, String actorUserId, LocalDateTime now) {
        data.mapper(FamilyChildMapper.class).updateStatus(id, "revoked", now);
        recordAudit(childUserId, actorUserId, "family_child_revoke",
                detail(Map.of("childUserId", childUserId)), now);
    }

    /** B3 GET /family-children：admin 全量。 */
    List<FamilyChild> listAllLinks() {
        return data.mapper(FamilyChildMapper.class).listAll();
    }

    /** B3 GET /family-children：守护人视图（本人关联，不限 status）。 */
    List<FamilyChild> listLinksByGuardian(String guardianUserId) {
        return data.mapper(FamilyChildMapper.class).listByGuardian(guardianUserId);
    }
    // ---------------------------------------------------------------- 策略

    ParentalPolicy getPolicy(String childUserId) {
        return data.mapper(ParentalPolicyMapper.class).findByChild(childUserId);
    }

    List<ParentalPolicy> listAllPolicies() {
        return data.mapper(ParentalPolicyMapper.class).listAll();
    }

    List<ParentalPolicy> listPoliciesByChildIds(List<String> childUserIds) {
        if (childUserIds == null || childUserIds.isEmpty()) {
            return List.of();
        }
        return data.mapper(ParentalPolicyMapper.class).listByChildUserIds(childUserIds);
    }

    /**
     * 策略全量 upsert（PUT /policies/{childUserId}）：rev 新建 0/更新 +1（分发变更检测）；
     * upsert 仅写策略字段，pin_* 四列不受影响（mapper XML 保证）。审计 policy_update。
     *
     * @return 落库后回读的策略行（含新 rev）
     */
    ParentalPolicy putPolicy(String childUserId, PolicyDraft draft, String actorUserId, LocalDateTime now) {
        ParentalPolicy existing = data.mapper(ParentalPolicyMapper.class).findByChild(childUserId);
        int newRev = existing == null || existing.getRev() == null ? 0 : existing.getRev() + 1;
        ParentalPolicy row = new ParentalPolicy();
        row.setChildUserId(childUserId);
        row.setEnabled(draft.enabled() ? 1 : 0);
        row.setDailyLimitMinutes(draft.dailyLimitMinutes());
        row.setExtensionMinutes(draft.extensionMinutes());
        row.setWindowsJson(draft.windowsJson());
        row.setAllowedDomainsJson(draft.allowedDomainsJson());
        row.setMaxAgeRating(draft.maxAgeRating());
        row.setRev(newRev);
        row.setUpdatedAt(now);
        data.mapper(ParentalPolicyMapper.class).upsert(row);
        recordAudit(childUserId, actorUserId, "policy_update",
                detail(Map.of("childUserId", childUserId, "rev", newRev, "enabled", draft.enabled())), now);
        return data.mapper(ParentalPolicyMapper.class).findByChild(childUserId);
    }

    /**
     * 删策略=停治理（幂等；保留 usage/audit 与 family_child，分册1 §3.2）。审计 policy_delete（留痕 existed）。
     *
     * @return 本次是否真实删除了行（false=本无行，幂等 ok）
     */
    boolean deletePolicy(String childUserId, String actorUserId, LocalDateTime now) {
        int deleted = data.mapper(ParentalPolicyMapper.class).deleteByChild(childUserId);
        recordAudit(childUserId, actorUserId, "policy_delete",
                detail(Map.of("childUserId", childUserId, "existed", deleted > 0)), now);
        return deleted > 0;
    }

    /** 设/改/重置 PIN（同口；限流态归零）。审计 pin_set。调用方已做范围/存在/格式校验与 argon2id 散列。 */
    void setPin(String childUserId, String actorUserId, String pinHash, LocalDateTime now) {
        data.mapper(ParentalPolicyMapper.class).updatePin(childUserId, pinHash, now, now);
        recordAudit(childUserId, actorUserId, "pin_set", detail(Map.of("childUserId", childUserId)), now);
    }
    // ---------------------------------------------------------------- PIN 校验（客户端面 pin/verify）

    /**
     * PIN 校验全语义（批准提案③；分册1 §3.3）：
     * 无策略行=404（G16 不泄露）；未设 PIN=422；pin_locked_until 未到=429（限流态落库，多实例安全）；
     * 校验失败=fail_count+1 落库（第 3 次冷却 30s、第 5 次及以上锁定 5min；窗口过期后正确 PIN 仍可成功
     * 并归零——锁定是逐尝试窗口而非永久，守护人重置 PIN 为唯一解锁旁路），审计 pin_verify_fail；
     * 成功=限流态归零，审计 pin_verify_ok + extension_grant（minutes=策略 extensionMinutes，默认 30）。
     */
    VerifyOutcome verifyPin(String childUserId, String rawPin, LocalDateTime now) {
        ParentalPolicyMapper policies = data.mapper(ParentalPolicyMapper.class);
        ParentalPolicy policy = policies.findByChild(childUserId);
        if (policy == null) {
            throw ApiException.notFound("策略不存在");
        }
        if (policy.getPinHash() == null || policy.getPinHash().isBlank()) {
            throw ApiException.validation("该儿童尚未设置 PIN");
        }
        if (policy.getPinLockedUntil() != null && policy.getPinLockedUntil().isAfter(now)) {
            long remainSeconds = java.time.Duration.between(now, policy.getPinLockedUntil()).getSeconds();
            throw new ApiException(ErrorCode.RATE_LIMITED, "PIN 已锁定，剩余 " + Math.max(remainSeconds, 0) + "s");
        }
        if (!PinHasher.verify(rawPin, policy.getPinHash())) {
            int failCount = (policy.getPinFailCount() == null ? 0 : policy.getPinFailCount()) + 1;
            LocalDateTime lockedUntil = null;
            if (failCount >= PIN_LOCK_FAILURES) {
                lockedUntil = now.plusMinutes(PIN_LOCK_MINUTES);
            } else if (failCount >= PIN_COOLDOWN_FAILURES) {
                lockedUntil = now.plusSeconds(PIN_COOLDOWN_SECONDS);
            }
            policies.updatePinRate(childUserId, failCount, lockedUntil, now);
            Map<String, Object> failDetail = new LinkedHashMap<>();
            failDetail.put("childUserId", childUserId);
            failDetail.put("failCount", failCount);
            failDetail.put("lockedUntil", lockedUntil == null ? "" : lockedUntil.toString());
            recordAudit(childUserId, null, "pin_verify_fail", detail(failDetail), now);
            throw new ApiException(ErrorCode.FORBIDDEN, "PIN 校验失败");
        }
        policies.updatePinRate(childUserId, 0, null, now);
        int minutes = policy.getExtensionMinutes() == null || policy.getExtensionMinutes() <= 0
                ? DEFAULT_EXTENSION_MINUTES : policy.getExtensionMinutes();
        LocalDateTime validUntil = now.plusMinutes(minutes);
        recordAudit(childUserId, null, "pin_verify_ok",
                detail(Map.of("childUserId", childUserId)), now);
        Map<String, Object> grantDetail = new LinkedHashMap<>();
        grantDetail.put("childUserId", childUserId);
        grantDetail.put("minutes", minutes);
        grantDetail.put("validUntil", validUntil.toString());
        recordAudit(childUserId, null, "extension_grant", detail(grantDetail), now);
        return new VerifyOutcome("extension", minutes, validUntil);
    }
    // ---------------------------------------------------------------- 使用聚合（批准提案①：仅域级秒数）

    /** 同 (child,date,domain) 覆盖语义 upsert（离线补报重放幂等，分册2 §6.3；B3 上报端点消费）。 */
    void upsertUsage(String childUserId, java.time.LocalDate usageDate, String domain, int seconds,
                     LocalDateTime now) {
        var row = new com.bb_docs.hermitix.parental.model.ParentalUsageDaily();
        row.setId(UUID.randomUUID().toString());
        row.setChildUserId(childUserId);
        row.setUsageDate(usageDate);
        row.setDomain(domain);
        row.setSeconds(seconds);
        row.setUpdatedAt(now);
        data.mapper(ParentalUsageDailyMapper.class).upsert(row);
    }

    /** 保留期清理（批准提案①：90 天口径）：删 usage_date 早于 today-retentionDays 的行，返回行数。 */
    int purgeUsageRetention() {
        LocalDate cutoff = LocalDate.now().minusDays(config.usageRetentionDays());
        int deleted = data.mapper(ParentalUsageDailyMapper.class).deleteOlderThan(cutoff);
        if (deleted > 0) {
            LOG.info("parental usage retention: 清理 {} 天以前使用行 {} 条", config.usageRetentionDays(), deleted);
        }
        return deleted;
    }

    /** 使用报告查询（B3 GET /usage；批准提案①：仅域级秒数，from/to 含端点；隐私口径=守护人+admin，范围判定在端点层）。 */
    List<ParentalUsageDaily> listUsage(String childUserId, LocalDate from, LocalDate to) {
        return data.mapper(ParentalUsageDailyMapper.class).listByChildAndDateRange(childUserId, from, to);
    }
    // ---------------------------------------------------------------- 内容分级（B3；批准提案②：三档闭集；未分级=无行=fail-open）

    /**
     * 分级 upsert：新建 rev=0 / 既有 rev+1（分发变更检测，与策略 rev 同口径）。审计 rating_set。
     *
     * @return 落库后的 rev
     */
    int setRating(String domain, String itemId, int ageRating, String actorUserId, LocalDateTime now) {
        ContentRatingMapper ratings = data.mapper(ContentRatingMapper.class);
        ContentRating existing = ratings.findByDomainAndItem(domain, itemId);
        int newRev = existing == null || existing.getRev() == null ? 0 : existing.getRev() + 1;
        ContentRating row = new ContentRating();
        row.setId(existing != null ? existing.getId() : UUID.randomUUID().toString());
        row.setDomain(domain);
        row.setItemId(itemId);
        row.setAgeRating(ageRating);
        row.setUpdatedBy(actorUserId);
        row.setRev(newRev);
        row.setUpdatedAt(now);
        ratings.upsert(row);
        Map<String, Object> fields = new LinkedHashMap<>();
        fields.put("domain", domain);
        fields.put("itemId", itemId);
        fields.put("ageRating", ageRating);
        fields.put("rev", newRev);
        recordAudit(null, actorUserId, "rating_set", detail(fields), now);
        return newRev;
    }

    /** 移除分级=回落 fail-open（无行=未分级=客户端不拦截，批准提案②/G6 误拦截 0）。审计 rating_delete（留痕 existed）。 */
    boolean deleteRating(String domain, String itemId, String actorUserId, LocalDateTime now) {
        int deleted = data.mapper(ContentRatingMapper.class).deleteByDomainAndItem(domain, itemId);
        Map<String, Object> fields = new LinkedHashMap<>();
        fields.put("domain", domain);
        fields.put("itemId", itemId);
        fields.put("existed", deleted > 0);
        recordAudit(null, actorUserId, "rating_delete", detail(fields), now);
        return deleted > 0;
    }

    /** 单条分级（fail-open 数据面断言用：null=未分级=无行）。 */
    ContentRating getRating(String domain, String itemId) {
        return data.mapper(ContentRatingMapper.class).findByDomainAndItem(domain, itemId);
    }

    /** 分级列表（B3 GET /ratings；domain=null 全域；分页 offset/limit 端点层钳制）。 */
    List<ContentRating> listRatings(String domain, long offset, int limit) {
        return data.mapper(ContentRatingMapper.class).listPaged(domain, offset, limit);
    }

    /** 单域分级全量（LRN-20 SPI ageRatings 数据面；ContentRatingMapper.listByDomain 既有查询，无新 SQL）。 */
    List<ContentRating> listRatingsByDomain(String domain) {
        return data.mapper(ContentRatingMapper.class).listByDomain(domain);
    }

    long countRatings(String domain) {
        return data.mapper(ContentRatingMapper.class).countPaged(domain);
    }

    // ---------------------------------------------------------------- B5：ratings/export（客户端全量/增量拉取，分册1 §3.3/§4.3）

    /** 全量导出（domain=null 全域；顺序稳定 domain,item_id；客户端本地过滤数据面，MED-08 衔接）。 */
    List<ContentRating> listRatingsForExport(String domain) {
        return data.mapper(ContentRatingMapper.class).listForExport(domain);
    }

    /** 增量导出：rev>sinceRev 或 rev=0（新建未更新条目；超集口径，客户端幂等应用——会话内新增分级亦可见）。 */
    List<ContentRating> listRatingsIncremental(String domain, int sinceRev) {
        return data.mapper(ContentRatingMapper.class).listIncrementalForExport(domain, sinceRev);
    }

    /** 导出水位：范围内 max rev（空=0；客户端作下次增量 sinceRev 基准，按域口径）。 */
    long maxRatingRev(String domain) {
        return data.mapper(ContentRatingMapper.class).maxRev(domain);
    }

    // ---------------------------------------------------------------- 审计/计数

    void recordAudit(String childUserId, String actorUserId, String action, String detailJson,
                     LocalDateTime now) {
        ParentalAuditEvent event = new ParentalAuditEvent();
        event.setChildUserId(childUserId);
        event.setActorUserId(actorUserId);
        event.setAction(action);
        event.setDetailJson(detailJson);
        event.setOccurredAt(now);
        data.mapper(ParentalAuditMapper.class).insert(event);
    }

    List<ParentalAuditEvent> listAudit(String childUserId, long offset, int limit) {
        return data.mapper(ParentalAuditMapper.class).listByChild(childUserId, offset, limit);
    }

    long countAudit(String childUserId) {
        return data.mapper(ParentalAuditMapper.class).countByChild(childUserId);
    }

    /**
     * 审计分页查询（B5 GET /audit）：childUserIds null=不过滤儿童（admin 全量）；非 null=IN 过滤（守护人=在管儿童）；
     * action/from/to null=不过滤。空 childUserIds 列表=防御回落空结果（端点层已短路；防 IN () 语法错）。
     */
    List<ParentalAuditEvent> queryAudit(List<String> childUserIds, String action, LocalDateTime from,
                                        LocalDateTime to, long offset, int limit) {
        if (childUserIds != null && childUserIds.isEmpty()) {
            return List.of();
        }
        return data.mapper(ParentalAuditMapper.class).listFiltered(childUserIds, action, from, to, offset, limit);
    }

    /** 审计计数（与 queryAudit 同过滤口径）。 */
    long countAuditFiltered(List<String> childUserIds, String action, LocalDateTime from, LocalDateTime to) {
        if (childUserIds != null && childUserIds.isEmpty()) {
            return 0L;
        }
        return data.mapper(ParentalAuditMapper.class).countFiltered(childUserIds, action, from, to);
    }

    /** 健康探针指标。 */
    long policyCount() {
        return data.mapper(ParentalPolicyMapper.class).countAll();
    }

    long usageCount() {
        return data.mapper(ParentalUsageDailyMapper.class).countAll();
    }

    long ratingCount() {
        return data.mapper(ContentRatingMapper.class).countAll();
    }

    private static String detail(Map<String, ?> fields) {
        try {
            return JSON.writeValueAsString(new LinkedHashMap<String, Object>(fields));
        } catch (Exception failure) {
            return "{}";
        }
    }
}
