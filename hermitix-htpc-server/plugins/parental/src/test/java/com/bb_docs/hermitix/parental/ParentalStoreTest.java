package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.mapper.FamilyChildMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalAuditMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalPolicyMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalUsageDailyMapper;
import com.bb_docs.hermitix.parental.mapper.ParentalMappers;
import com.bb_docs.hermitix.parental.model.FamilyChild;
import com.bb_docs.hermitix.parental.model.ParentalAuditEvent;
import com.bb_docs.hermitix.parental.model.ParentalPolicy;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * COM-12 · B1/B2 store 层测试：family_child 关联、策略 upsert rev 语义与 pin_* 列保护、
 * usage upsert 幂等与保留期清理、PIN 限流全语义（批准提案③：3 次冷却 30s/5 次锁定 5min，落库）。
 * 夹具同 ParentalSchemaH2Test（真实 Flyway + 生产 mapper XML）。
 */
class ParentalStoreTest {

    private static final LocalDateTime T0 = LocalDateTime.of(2026, 12, 16, 10, 0, 0);

    private ParentalH2DataAccess data;
    private ParentalStore store;

    @BeforeEach
    void setUp() {
        data = ParentalH2DataAccess.start();
        data.ensureAuthPermissionTables();
        data.migrate(List.of(ParentalH2DataAccess.MIGRATION_LOCATION), ParentalH2DataAccess.HISTORY_TABLE);
        data.registerMappers(ParentalMappers.all());
        data.assertMappersRegistered(ParentalMappers.all());
        store = new ParentalStore(data, ParentalConfig.empty());
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }
    // ---------- family_child 关联 ----------

    @Test
    @DisplayName("family_child：关联写入 + active 判定 + 守护人列表 + revoked 后脱钩")
    void familyChildLinkAndScope() {
        FamilyChildMapper links = data.mapper(FamilyChildMapper.class);
        FamilyChild row = new FamilyChild();
        row.setId("fc-1");
        row.setGuardianUserId("dad");
        row.setChildUserId("kid1");
        row.setStatus("active");
        row.setCreatedAt(T0);
        row.setUpdatedAt(T0);
        assertEquals(1, links.insert(row));

        assertNotNull(links.findActive("kid1", "dad"), "active 关联可查");
        assertNull(links.findActive("kid1", "mom"), "非本人守护关系不可查");
        assertNull(links.findActive("kid2", "dad"), "无关联不可查");
        assertTrue(store.isManagedBy("kid1", "dad"));
        assertEquals(List.of("kid1"), store.listManagedChildIds("dad"));

        // revoked 后脱钩（守护关系撤销=不在管）
        assertEquals(1, links.updateStatus("fc-1", "revoked", T0.plusHours(1)));
        assertNull(links.findActive("kid1", "dad"));
        assertEquals(List.of(), store.listManagedChildIds("dad"));
    }

    // ---------- 策略 upsert rev 语义 ----------

    @Test
    @DisplayName("策略 upsert：新建 rev=0、更新 rev+1；pin_* 列不受策略写入影响")
    void policyUpsertRevAndPinProtection() {
        // 新建：rev=0，Q9 缺省值由端点层给（store 只写草稿值）
        ParentalPolicy first = store.putPolicy("kid1",
                new ParentalStore.PolicyDraft(false, 60, 30, null, null, null), "dad", T0);
        assertNotNull(first);
        assertEquals(0, first.getRev(), "新建 rev=0");
        assertEquals(0, first.getEnabled());

        // 设 PIN
        String hash = PinHasher.hash("1234");
        store.setPin("kid1", "dad", hash, T0.plusMinutes(1));
        ParentalPolicy pinned = store.getPolicy("kid1");
        assertNotNull(pinned.getPinHash());
        assertEquals(0, pinned.getPinFailCount());

        // 更新策略：rev+1，pin_* 列保持（mapper upsert 仅策略字段）
        ParentalPolicy second = store.putPolicy("kid1",
                new ParentalStore.PolicyDraft(true, 90, 30, "[{\"days\":[6,7],\"startMin\":600,\"endMin\":1260}]",
                        "[\"media\"]", 2),
                "dad", T0.plusMinutes(2));
        assertEquals(1, second.getRev(), "更新 rev+1");
        assertEquals(1, second.getEnabled());
        assertEquals(90, second.getDailyLimitMinutes());
        assertEquals(2, second.getMaxAgeRating());
        assertEquals(hash, second.getPinHash(), "策略写入不得清 PIN");
        assertNotNull(second.getPinUpdatedAt());

        // 再更新：rev 继续递增
        ParentalPolicy third = store.putPolicy("kid1",
                new ParentalStore.PolicyDraft(true, 45, 30, null, null, null), "dad", T0.plusMinutes(3));
        assertEquals(2, third.getRev());
        assertNull(third.getWindowsJson(), "显式 null 清除时段窗");

        // 审计留痕：policy_update ×3（另有 pin_set ×1 不计入）
        List<ParentalAuditEvent> events = store.listAudit("kid1", 0, 10);
        assertEquals(3, events.stream().filter(e -> "policy_update".equals(e.getAction())).count());
        assertEquals(1, events.stream().filter(e -> "pin_set".equals(e.getAction())).count());
        assertEquals(4, store.countAudit("kid1"));
    }
    // ---------- usage upsert 幂等 + 保留期 ----------

    @Test
    @DisplayName("usage upsert：同 (child,date,domain) 覆盖不重复计数；保留期 90 天清理")
    void usageUpsertIdempotentAndRetention() {
        ParentalUsageDailyMapper usage = data.mapper(ParentalUsageDailyMapper.class);
        // 以真实当前日为锚（purgeUsageRetention 内部用 LocalDate.now()），避免日期硬编码漂移
        LocalDate today = LocalDate.now();

        store.upsertUsage("kid1", today, "media", 100, T0);
        store.upsertUsage("kid1", today, "media", 250, T0.plusMinutes(5));
        store.upsertUsage("kid1", today, "learn", 50, T0.plusMinutes(10));
        List<com.bb_docs.hermitix.parental.model.ParentalUsageDaily> rows =
                usage.listByChildAndDateRange("kid1", today.minusDays(1), today.plusDays(1));
        assertEquals(2, rows.size(), "同键覆盖不得产生第二行");
        var mediaRow = rows.stream().filter(r -> "media".equals(r.getDomain())).findFirst().orElseThrow();
        assertEquals(250, mediaRow.getSeconds(), "离线补报重放=同键覆盖语义");

        // 保留期（90 天）：cutoff=today-90；usage_date < cutoff 删除
        store.upsertUsage("kid1", today.minusDays(91), "media", 999, T0);
        store.upsertUsage("kid1", today.minusDays(90), "media", 888, T0);
        long before = usage.countAll();
        int deleted = store.purgeUsageRetention();
        assertEquals(1, deleted, "仅 91 天前行被清理");
        assertEquals(before - 1, usage.countAll());
        var afterRows = usage.listByChildAndDateRange("kid1", LocalDate.of(2020, 1, 1), today.plusDays(1));
        assertTrue(afterRows.stream().noneMatch(r -> r.getSeconds() == 999), "超保留期行已删");
        assertTrue(afterRows.stream().anyMatch(r -> r.getSeconds() == 888), "保留期边界行（第 90 天）保留");
    }
    // ---------- PIN 限流全语义（批准提案③） ----------

    @Test
    @DisplayName("PIN 限流：3 次失败冷却 30s、5 次锁定 5min（落库）、成功归零、grant 恰 30min 口径")
    void pinRateLimitFullCycle() {
        // 前置：策略行（extensionMinutes=45 验证 grant 跟随策略值）+ PIN
        store.putPolicy("kid1", new ParentalStore.PolicyDraft(true, 60, 45, null, null, null), "dad", T0);
        store.setPin("kid1", "dad", PinHasher.hash("1234"), T0);

        // 失败 1/2：无锁定
        assertThrows403(() -> store.verifyPin("kid1", "9999", T0));
        assertThrows403(() -> store.verifyPin("kid1", "9999", T0));
        ParentalPolicy p2 = store.getPolicy("kid1");
        assertEquals(2, p2.getPinFailCount());
        assertNull(p2.getPinLockedUntil(), "2 次失败不锁定");

        // 失败 3：冷却 30s（pin_locked_until 落库）
        assertThrows403(() -> store.verifyPin("kid1", "9999", T0));
        ParentalPolicy p3 = store.getPolicy("kid1");
        assertEquals(3, p3.getPinFailCount());
        assertNotNull(p3.getPinLockedUntil());
        assertEquals(T0.plusSeconds(ParentalStore.PIN_COOLDOWN_SECONDS), p3.getPinLockedUntil(), "3 次失败冷却 30s");

        // 冷却窗口内任何尝试 → 429（不校验 PIN、不计数）
        ApiException locked = assertThrows(ApiException.class, () -> store.verifyPin("kid1", "1234", T0.plusSeconds(10)));
        assertEquals(ErrorCode.RATE_LIMITED, locked.code());
        assertEquals(429, locked.httpStatus());
        assertEquals(3, store.getPolicy("kid1").getPinFailCount(), "429 不增加失败计数");

        // 冷却窗口过期：失败 4（4>=3 且 <5）→ 再冷却 30s
        assertThrows403(() -> store.verifyPin("kid1", "9999", T0.plusSeconds(31)));
        ParentalPolicy p4 = store.getPolicy("kid1");
        assertEquals(4, p4.getPinFailCount());
        assertEquals(T0.plusSeconds(61), p4.getPinLockedUntil(), "第 4 次失败再冷却 30s（自本次起算）");

        // 窗口过期：失败 5 → 锁定 5min
        assertThrows403(() -> store.verifyPin("kid1", "9999", T0.plusSeconds(62)));
        ParentalPolicy p5 = store.getPolicy("kid1");
        assertEquals(5, p5.getPinFailCount());
        assertEquals(T0.plusSeconds(62).plusMinutes(ParentalStore.PIN_LOCK_MINUTES), p5.getPinLockedUntil(),
                "5 次失败锁定 5min");

        // 锁定窗口内 → 429
        assertThrows(ApiException.class, () -> store.verifyPin("kid1", "1234", T0.plusSeconds(120)));

        // 锁定窗口过期：正确 PIN → 成功，限流态归零，grant 跟随策略 extensionMinutes=45
        ParentalStore.VerifyOutcome outcome =
                store.verifyPin("kid1", "1234", T0.plusSeconds(62).plusMinutes(ParentalStore.PIN_LOCK_MINUTES).plusSeconds(1));
        assertEquals("extension", outcome.grantType());
        assertEquals(45, outcome.minutes(), "grant 分钟=策略 extensionMinutes（恰值不漂移，默认 30 兜底）");
        ParentalPolicy done = store.getPolicy("kid1");
        assertEquals(0, done.getPinFailCount(), "成功归零失败计数");
        assertNull(done.getPinLockedUntil(), "成功归零锁定截止");

        // 审计链：pin_verify_fail ×5 + pin_verify_ok ×1 + extension_grant ×1
        List<ParentalAuditEvent> events = store.listAudit("kid1", 0, 20);
        assertEquals(5, events.stream().filter(e -> "pin_verify_fail".equals(e.getAction())).count());
        assertEquals(1, events.stream().filter(e -> "pin_verify_ok".equals(e.getAction())).count());
        assertEquals(1, events.stream().filter(e -> "extension_grant".equals(e.getAction())).count());
    }

    @Test
    @DisplayName("PIN 边界：无策略行 404、未设 PIN 422（extension_minutes NOT NULL DEFAULT 30，store 兜底分支不可达不测）")
    void pinVerifyEdgeCases() {
        // 无策略行 → 404（G16）
        ApiException noPolicy = assertThrows(ApiException.class, () -> store.verifyPin("nobody", "1234", T0));
        assertEquals(ErrorCode.NOT_FOUND, noPolicy.code());

        // 有策略未设 PIN → 422
        store.putPolicy("kid2", new ParentalStore.PolicyDraft(true, 60, 30, null, null, null), "dad", T0);
        ApiException noPin = assertThrows(ApiException.class, () -> store.verifyPin("kid2", "1234", T0));
        assertEquals(ErrorCode.VALIDATION, noPin.code());
        assertEquals(422, noPin.httpStatus());
    }

    private static void assertThrows403(ThrowingRunnable runnable) {
        ApiException failure = assertThrows(ApiException.class, runnable::run);
        assertEquals(ErrorCode.FORBIDDEN, failure.code(), "错误 PIN=403（限流前）");
        assertEquals(403, failure.httpStatus());
    }

    @FunctionalInterface
    private interface ThrowingRunnable {
        void run();
    }
}