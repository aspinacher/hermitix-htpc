package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.mapper.ContentRatingMapper;
import com.bb_docs.hermitix.parental.mapper.FamilyChildMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalMappers;
import com.bb_docs.hermitix.parental.model.ContentRating;
import com.bb_docs.hermitix.parental.model.FamilyChild;
import com.bb_docs.hermitix.server.api.spi.DomainUsageDaily;
import com.bb_docs.hermitix.server.api.spi.ParentalGovernance;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * LRN-20 实施批（L0）：ParentalGovernance SPI 实现的 H2 实证（分册1 §6/分册2 §6 L0 口径）。
 * 夹具同 ParentalStoreTest（真实 Flyway + 生产 mapper XML）；数据面口径=分册1 §4 fail-open 全口径
 * （批准提案②/G6 误拦截 0）：无策略行/enabled≠1/maxAgeRating=null → cap=null=不过滤；未分级=无行=不在映射。
 */
class ParentalGovernanceServiceTest {

    private static final LocalDateTime T0 = LocalDateTime.of(2026, 12, 16, 10, 0, 0);

    private ParentalH2DataAccess data;
    private ParentalStore store;
    private ParentalGovernance governance;

    @BeforeEach
    void setUp() {
        data = ParentalH2DataAccess.start();
        data.ensureAuthPermissionTables();
        data.migrate(List.of(ParentalH2DataAccess.MIGRATION_LOCATION), ParentalH2DataAccess.HISTORY_TABLE);
        data.registerMappers(ParentalMappers.all());
        data.assertMappersRegistered(ParentalMappers.all());
        store = new ParentalStore(data, ParentalConfig.empty());
        governance = new ParentalGovernanceService(store);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    // ---------- isManagedChild（kid 画像识别，分册1 §1） ----------

    @Test
    @DisplayName("isManagedChild：active=在管（守护人任意）；revoked/无行/空白=false")
    void isManagedChildProfile() {
        seedLink("fc-1", "dad", "kid1", "active");
        seedLink("fc-2", "mom", "kid2", "revoked");

        assertTrue(governance.isManagedChild("kid1"), "active 关联=在管儿童（守护人任意）");
        assertFalse(governance.isManagedChild("kid2"), "revoked 关联=不在管");
        assertFalse(governance.isManagedChild("kid-none"), "无关联行=不在管");
        assertFalse(governance.isManagedChild(null), "null 防御");
        assertFalse(governance.isManagedChild("  "), "空白防御");
        assertFalse(governance.isManagedChild("dad"), "守护人本人非儿童（无 child 行）");
    }

    // ---------- managesChild / listManagedChildIds（守护人范围，G16） ----------

    @Test
    @DisplayName("managesChild/listManagedChildIds：active 范围判定；revoked 脱钩；多儿童聚合")
    void guardianScope() {
        seedLink("fc-1", "dad", "kid1", "active");
        seedLink("fc-2", "dad", "kid2", "active");
        seedLink("fc-3", "mom", "kid3", "active");

        assertTrue(governance.managesChild("dad", "kid1"));
        assertTrue(governance.managesChild("dad", "kid2"));
        assertFalse(governance.managesChild("mom", "kid1"), "非本人守护关系");
        assertFalse(governance.managesChild("dad", "kid3"), "他人在管儿童");
        assertEquals(List.of("kid1", "kid2"), governance.listManagedChildIds("dad"));
        assertEquals(List.of("kid3"), governance.listManagedChildIds("mom"));
        assertEquals(List.of(), governance.listManagedChildIds("nobody"), "无关联守护人=空列表");

        // revoked 后脱钩（ParentalEndpointsTest G16 同语义）
        data.mapper(FamilyChildMapper.class).updateStatus("fc-1", "revoked", T0.plusHours(1));
        assertFalse(governance.managesChild("dad", "kid1"));
        assertFalse(governance.isManagedChild("kid1"));
        assertEquals(List.of("kid2"), governance.listManagedChildIds("dad"));
    }

    // ---------- effectiveChildAgeCap（LRN-20 过滤判定单点；fail-open 四口径之三） ----------

    @Test
    @DisplayName("effectiveChildAgeCap：enabled=1→maxAgeRating（可 null=不限）；无策略/enabled=0→null（不过滤）")
    void effectiveCapFailOpen() {
        // 无策略行（Q9 默认 enabled=false 口径）→ null=不过滤
        assertNull(governance.effectiveChildAgeCap("kid-none"), "无策略行=fail-open 不过滤");

        // enabled=1 + maxAgeRating=2 → 2
        store.putPolicy("kid1", new ParentalStore.PolicyDraft(true, 60, 30, null, null, 2), "dad", T0);
        assertEquals(2, governance.effectiveChildAgeCap("kid1"));

        // enabled=1 + maxAgeRating=null（显式不限，分册1 §3.3）→ null=不过滤
        store.putPolicy("kid2", new ParentalStore.PolicyDraft(true, 60, 30, null, null, null), "dad", T0);
        assertNull(governance.effectiveChildAgeCap("kid2"), "maxAgeRating=null=不限");

        // enabled=0（即使设有 maxAgeRating）→ null=不过滤
        store.putPolicy("kid3", new ParentalStore.PolicyDraft(false, 60, 30, null, null, 3), "dad", T0);
        assertNull(governance.effectiveChildAgeCap("kid3"), "enabled=0=不过滤");

        // 删策略=停治理 → null=不过滤
        store.deletePolicy("kid1", "dad", T0.plusMinutes(1));
        assertNull(governance.effectiveChildAgeCap("kid1"), "策略删除=fail-open 不过滤");

        assertNull(governance.effectiveChildAgeCap(null), "null 防御");
    }

    // ---------- ageRatings（content_rating 查询面；同源断言：同 content_rating 表） ----------

    @Test
    @DisplayName("ageRatings：域过滤+跨域隔离+未分级无行；与 ratings 端点同表同源（listByDomain 同 mapper）")
    void ageRatingsRegistry() {
        store.setRating("learn", "course-1", 1, "dad", T0);
        store.setRating("learn", "course-2", 3, "dad", T0.plusMinutes(1));
        store.setRating("media", "video-1", 3, "dad", T0.plusMinutes(2));

        Map<String, Integer> learn = governance.ageRatings("learn");
        assertEquals(Map.of("course-1", 1, "course-2", 3), learn);
        assertEquals(Map.of("video-1", 3), governance.ageRatings("media"), "跨域隔离");

        // 同源断言：SPI 映射与 ratings 端点数据面（ContentRatingMapper 同表）逐行一致——差=0
        List<ContentRating> rows = data.mapper(ContentRatingMapper.class).listByDomain("learn");
        assertEquals(rows.size(), learn.size());
        for (ContentRating row : rows) {
            assertEquals(row.getAgeRating(), learn.get(row.getItemId()),
                    "SPI 分级映射必须与 content_rating 表同源（item=" + row.getItemId() + "）");
        }

        // 未分级=无行=不在映射（fail-open 数据面）；空域=空映射
        assertFalse(learn.containsKey("course-none"), "未分级课程不在映射=可见");
        assertEquals(Map.of(), governance.ageRatings("games"), "无分级行的域=空映射");

        // 移除分级=回落 fail-open（映射同步消失）
        store.deleteRating("learn", "course-1", "dad", T0.plusMinutes(3));
        assertFalse(governance.ageRatings("learn").containsKey("course-1"), "移除分级=回落未分级");
    }

    // ---------- listDomainUsage（LRN-10 时长口径；L2 批消费） ----------

    @Test
    @DisplayName("listDomainUsage：域过滤+日期含端点+domain=null 不过滤域；空儿童=空列表")
    void listDomainUsageRows() {
        LocalDate day1 = LocalDate.of(2026, 12, 10);
        LocalDate day2 = LocalDate.of(2026, 12, 11);
        LocalDate day3 = LocalDate.of(2026, 12, 12);
        store.upsertUsage("kid1", day1, "learn", 600, T0);
        store.upsertUsage("kid1", day2, "learn", 900, T0);
        store.upsertUsage("kid1", day2, "media", 120, T0);
        store.upsertUsage("kid1", day3, "learn", 300, T0);

        List<DomainUsageDaily> learnOnly =
                governance.listDomainUsage("kid1", "learn", day1, day2);
        assertEquals(2, learnOnly.size(), "域过滤+日期含端点（day3 排除）");
        assertEquals(new DomainUsageDaily(day1, 600), learnOnly.get(0));
        assertEquals(new DomainUsageDaily(day2, 900), learnOnly.get(1));

        List<DomainUsageDaily> allDomains =
                governance.listDomainUsage("kid1", null, day1, day3);
        assertEquals(4, allDomains.size(), "domain=null=不过滤域");

        assertEquals(List.of(), governance.listDomainUsage("kid-none", "learn", day1, day3));
        assertEquals(List.of(), governance.listDomainUsage(null, "learn", day1, day3), "null 防御");
    }

    // ---------- SPI 形态 ----------

    @Test
    @DisplayName("SPI 契约：实现类实现 ParentalGovernance（registerService 消费类型）")
    void implementsSpiContract() {
        assertTrue(governance instanceof ParentalGovernance);
    }

    // ---------- 夹具 ----------

    private void seedLink(String id, String guardianUserId, String childUserId, String status) {
        FamilyChild row = new FamilyChild();
        row.setId(id);
        row.setGuardianUserId(guardianUserId);
        row.setChildUserId(childUserId);
        row.setStatus(status);
        row.setCreatedAt(T0);
        row.setUpdatedAt(T0);
        data.mapper(FamilyChildMapper.class).insert(row);
    }
}
