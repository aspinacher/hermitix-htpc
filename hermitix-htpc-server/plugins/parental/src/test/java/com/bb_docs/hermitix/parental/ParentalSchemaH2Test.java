package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.mapper.ParentalMappers;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.SQLException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * COM-12 · B1 数据模型批 H2 实证（分册1 §2.3 终稿 DDL）：V1-V3 迁移全 success（now at version 3；
 * V3=2026-12-17 其他域 P0 批守护人 usage:read 补授）+ 五表结构读写 + uk 正反 +
 * 双库纪律（无外键/独立索引/TINYINT/TEXT/DATE 方言项）+ V2/V3 权限种子。
 * 夹具 = ParentalH2DataAccess（真实 Flyway + MODE=MySQL + 生产 mapper XML），惯例同 LearnLmsDataModelTest。
 */
class ParentalSchemaH2Test {

    private ParentalH2DataAccess data;
    private org.flywaydb.core.api.output.MigrateResult migration;

    @BeforeEach
    void setUp() {
        data = ParentalH2DataAccess.start();
        data.ensureAuthPermissionTables();
        migration = data.migrate(List.of(ParentalH2DataAccess.MIGRATION_LOCATION), ParentalH2DataAccess.HISTORY_TABLE);
        data.registerMappers(ParentalMappers.all());
        data.assertMappersRegistered(ParentalMappers.all());
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }
    // ---------- 迁移 H2 实证 ----------

    @Test
    @DisplayName("迁移 H2 实证：V1-V3 全 success + now at version 3")
    void migrationV3AppliedOnH2() throws Exception {
        assertTrue(migration.success, "Flyway 迁移必须成功");
        List<String> applied = new ArrayList<>();
        String history = ParentalH2DataAccess.HISTORY_TABLE;
        try (var conn = data.dataSource().getConnection();
             var st = conn.createStatement();
             var rs = st.executeQuery("SELECT \"version\", \"success\" FROM \"" + history + "\" WHERE \"type\" = 'SQL' ORDER BY \"installed_rank\"")) {
            while (rs.next()) {
                assertTrue(rs.getBoolean(2), "V" + rs.getString(1) + " history success 必须为 true");
                applied.add(rs.getString(1));
            }
        }
        assertEquals(List.of("1", "2", "3"), applied, "V1-V3 必须全部应用且无更多版本（V3=守护人 usage:read 补授）");
    }
    @Test
    @DisplayName("五表结构：全存在且列数照分册1 §2.3 终稿 DDL（合计 38 列）")
    void fiveTableStructures() throws Exception {
        Map<String, Integer> expected = new LinkedHashMap<>();
        expected.put("FAMILY_CHILD", 6);
        expected.put("PARENTAL_POLICY", 13);
        expected.put("CONTENT_RATING", 7);
        expected.put("PARENTAL_USAGE_DAILY", 6);
        expected.put("PARENTAL_AUDIT", 6);
        int total = 0;
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            for (Map.Entry<String, Integer> entry : expected.entrySet()) {
                try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.columns WHERE UPPER(table_name) = '" + entry.getKey() + "'")) {
                    rs.next();
                    assertEquals(entry.getValue().intValue(), rs.getInt(1), entry.getKey() + " 列数与 V1 DDL 不符");
                }
                total += entry.getValue();
            }
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.tables WHERE UPPER(table_name) IN ('FAMILY_CHILD', 'PARENTAL_POLICY', 'CONTENT_RATING', 'PARENTAL_USAGE_DAILY', 'PARENTAL_AUDIT')")) {
                rs.next();
                assertEquals(5, rs.getInt(1), "5 张 parental 表必须全部存在");
            }
        }
        assertEquals(38, total);
    }

    @Test
    @DisplayName("双库纪律：零外键 + 孤儿引用可写实证")
    void noForeignKeyConstraints() throws Exception {
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS WHERE CONSTRAINT_TYPE = 'FOREIGN KEY'")) {
                rs.next();
                assertEquals(0, rs.getInt(1), "V1 不得建外键（双库纪律，notification V1/learn V5 头注同款）");
            }
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM information_schema.REFERENTIAL_CONSTRAINTS")) {
                rs.next();
                assertEquals(0, rs.getInt(1), "REFERENTIAL_CONSTRAINTS 必须为空");
            }
            // 孤儿引用行为实证：guardian/child 指向不存在的用户仍可写（无外键，归属校验在端点层）
            st.execute("INSERT INTO family_child (id, guardian_user_id, child_user_id, status) VALUES ('orphan-fc', 'no-such-guardian', 'no-such-child', 'active')");
            st.execute("DELETE FROM family_child WHERE id = 'orphan-fc'");
        }
    }
    // ---------- uk 正反（直连 JDBC 绕过 upsert） ----------

    @Test
    @DisplayName("uk 正反：family_child/content_rating/usage_daily 唯一键拒重，按对生效")
    void uniqueKeysRejectDuplicates() throws Exception {
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            // uk_family_child(child_user_id)：同儿童第二条守护关系被拒
            st.execute("INSERT INTO family_child (id, guardian_user_id, child_user_id, status) VALUES ('fc1', 'dad', 'kid1', 'active')");
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO family_child (id, guardian_user_id, child_user_id, status) VALUES ('fc2', 'mom', 'kid1', 'active')"),
                    "uk_family_child 必须拒绝重复 child_user_id");
            // uk_content_rating(domain, item_id)：同域同条目被拒；不同域同条目可写
            st.execute("INSERT INTO content_rating (id, domain, item_id, age_rating, rev) VALUES ('cr1', 'media', 'item-1', 3, 0)");
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO content_rating (id, domain, item_id, age_rating, rev) VALUES ('cr2', 'media', 'item-1', 2, 0)"),
                    "uk_content_rating 必须拒绝重复 (domain,item_id)");
            st.execute("INSERT INTO content_rating (id, domain, item_id, age_rating, rev) VALUES ('cr3', 'book', 'item-1', 2, 0)");
            // uk_usage_daily(child, date, domain)：同键被拒；不同域可写
            st.execute("INSERT INTO parental_usage_daily (id, child_user_id, usage_date, domain, seconds) VALUES ('ud1', 'kid1', '2026-12-16', 'media', 100)");
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO parental_usage_daily (id, child_user_id, usage_date, domain, seconds) VALUES ('ud2', 'kid1', '2026-12-16', 'media', 200)"),
                    "uk_usage_daily 必须拒绝重复 (child_user_id,usage_date,domain)");
            st.execute("INSERT INTO parental_usage_daily (id, child_user_id, usage_date, domain, seconds) VALUES ('ud3', 'kid1', '2026-12-16', 'learn', 50)");
        }
    }

    // ---------- V2 权限种子 ----------

    @Test
    @DisplayName("V2/V3 权限种子：三权限点 + admin 全授 + 守护人（user 角色）usage:read（INSERT IGNORE 幂等）")
    void permissionSeedsApplied() throws Exception {
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            try (var rs = st.executeQuery("SELECT name FROM permissions ORDER BY name")) {
                List<String> names = new ArrayList<>();
                while (rs.next()) {
                    names.add(rs.getString(1));
                }
                assertEquals(List.of("parental:policy:manage", "parental:rating:manage", "parental:usage:read"), names);
            }
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM role_permissions WHERE role_name = 'admin' AND permission_name LIKE 'parental:%'")) {
                rs.next();
                assertEquals(3, rs.getInt(1), "admin 必须被授予 3 个 parental 权限点");
            }
            // 2026-12-17 其他域 P0 批（V3）：守护人（角色=user）补授 usage:read（COM-12 未决#7 修复；V2 仅 admin→守护人 403 缺口）
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM role_permissions WHERE role_name = 'user' AND permission_name = 'parental:usage:read'")) {
                rs.next();
                assertEquals(1, rs.getInt(1), "V3 必须授予守护人（user 角色）usage:read");
            }
            // 治理面不变：policy:manage/rating:manage 两点保持仅 admin（user 不得持有该两点）
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM role_permissions WHERE role_name = 'user' AND permission_name IN ('parental:policy:manage', 'parental:rating:manage')")) {
                rs.next();
                assertEquals(0, rs.getInt(1), "治理面权限点保持仅 admin");
            }
            // 幂等：重放 V2 语义（INSERT IGNORE）不产生重复行——直连重放同语句验证
            st.execute("INSERT IGNORE INTO permissions (name, description) VALUES ('parental:policy:manage', '家长控制策略管理：策略 CRUD/PIN 设改重置')");
            try (var rs = st.executeQuery("SELECT COUNT(*) FROM permissions WHERE name = 'parental:policy:manage'")) {
                rs.next();
                assertEquals(1, rs.getInt(1), "INSERT IGNORE 幂等：重放不重复");
            }
        }
    }
    // ---------- 双库方言项（H2 侧实证） ----------

    @Test
    @DisplayName("方言项 H2 实证：TINYINT/DEFAULT 生效 + DATE 回读 + TEXT 中文长内容回读")
    void dialectItemsOnH2() throws Exception {
        try (var conn = data.dataSource().getConnection(); var st = conn.createStatement()) {
            // DEFAULT 实证：省略 enabled/daily_limit_minutes/extension_minutes/pin_fail_count/rev，取 DDL 默认值（Q9 口径）
            st.execute("INSERT INTO parental_policy (child_user_id) VALUES ('kid-d')");
            try (var rs = st.executeQuery("SELECT enabled, daily_limit_minutes, extension_minutes, pin_fail_count, rev FROM parental_policy WHERE child_user_id = 'kid-d'")) {
                rs.next();
                assertEquals(0, rs.getInt(1), "enabled TINYINT DEFAULT 0（Q9 总开关默认关）");
                assertEquals(60, rs.getInt(2), "daily_limit_minutes DEFAULT 60（Q9 终签）");
                assertEquals(30, rs.getInt(3), "extension_minutes DEFAULT 30（SC-06 步5）");
                assertEquals(0, rs.getInt(4), "pin_fail_count DEFAULT 0");
                assertEquals(0, rs.getInt(5), "rev DEFAULT 0");
            }
        }
        // DATE 列 + mapper 回读（LocalDate）
        var usageRow = new com.bb_docs.hermitix.parental.model.ParentalUsageDaily();
        usageRow.setId("ud-mapper");
        usageRow.setChildUserId("kid1");
        usageRow.setUsageDate(java.time.LocalDate.of(2026, 12, 16));
        usageRow.setDomain("media");
        usageRow.setSeconds(321);
        usageRow.setUpdatedAt(java.time.LocalDateTime.of(2026, 12, 16, 20, 0));
        assertEquals(1, data.mapper(com.bb_docs.hermitix.parental.mapper.ParentalUsageDailyMapper.class).insert(usageRow));
        var back = data.mapper(com.bb_docs.hermitix.parental.mapper.ParentalUsageDailyMapper.class)
                .listByChildAndDateRange("kid1", java.time.LocalDate.of(2026, 12, 1), java.time.LocalDate.of(2026, 12, 31));
        assertEquals(1, back.size());
        assertEquals(java.time.LocalDate.of(2026, 12, 16), back.get(0).getUsageDate(), "DATE 列 LocalDate 回读");
        // TEXT detail_json 中文长内容回读
        var audit = new com.bb_docs.hermitix.parental.model.ParentalAuditEvent();
        audit.setChildUserId("kid1");
        audit.setActorUserId("dad");
        audit.setAction("policy_update");
        audit.setDetailJson("长详情内容测试".repeat(80));
        audit.setOccurredAt(java.time.LocalDateTime.of(2026, 12, 16, 20, 0));
        assertEquals(1, data.mapper(com.bb_docs.hermitix.parental.mapper.ParentalAuditMapper.class).insert(audit));
        List<com.bb_docs.hermitix.parental.model.ParentalAuditEvent> events =
                data.mapper(com.bb_docs.hermitix.parental.mapper.ParentalAuditMapper.class).listByChild("kid1", 0, 10);
        assertEquals(1, events.size());
        assertEquals("长详情内容测试".repeat(80), events.get(0).getDetailJson(), "TEXT 长内容回读");
        assertNotNull(events.get(0).getOccurredAt());
    }
}
