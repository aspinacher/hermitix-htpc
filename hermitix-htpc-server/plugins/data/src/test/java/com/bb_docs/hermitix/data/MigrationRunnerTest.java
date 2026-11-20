package com.bb_docs.hermitix.data;

import org.flywaydb.core.api.output.MigrateResult;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.sql.ResultSet;
import java.sql.Statement;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** Flyway 编排：版本推进、重复执行空转、自定义 history 表。 */
class MigrationRunnerTest {

    private DataAccess data;

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("Flyway：V1 迁移落地，history 记录 version=1 success=true")
    void appliesVersionedMigrationAndRecordsHistory() throws Exception {
        data = H2Support.raw(H2Support.uniqueTag());
        MigrateResult first = data.migrate(List.of("classpath:db/migration"));
        assertEquals(1, first.migrationsExecuted);
        assertTrue(first.success);

        try (Connection connection = data.dataSource().getConnection();
                Statement statement = connection.createStatement();
                ResultSet rs = statement.executeQuery(
                        "SELECT \"version\", \"description\", \"success\" FROM \"flyway_schema_history\" "
                                + "WHERE \"type\" = 'SQL' ORDER BY \"installed_rank\"")) {
            assertTrue(rs.next());
            assertEquals("1", rs.getString("version"));
            assertEquals("create note", rs.getString("description"));
            assertTrue(rs.getBoolean("success"));
            assertFalse(rs.next(), "只有一条 SQL 迁移记录");
        }
    }

    @Test
    @DisplayName("Flyway：第二次 migrate 空转（版本已推进，无重复执行）")
    void secondRunIsNoOp() {
        data = H2Support.raw(H2Support.uniqueTag());
        assertEquals(1, data.migrate(List.of("classpath:db/migration")).migrationsExecuted);
        MigrateResult second = data.migrate(List.of("classpath:db/migration"));
        assertEquals(0, second.migrationsExecuted);
        assertTrue(second.success);
    }

    @Test
    @DisplayName("Flyway：自定义 history 表生效（每插件独立 history，01 §7）")
    void customHistoryTableIsHonored() throws Exception {
        data = H2Support.raw(H2Support.uniqueTag());
        MigrateResult result = data.migrate(List.of("classpath:db/migration"), "flyway_history_data_plugin");
        assertEquals(1, result.migrationsExecuted);
        try (Connection connection = data.dataSource().getConnection();
                Statement statement = connection.createStatement();
                ResultSet rs = statement.executeQuery(
                        "SELECT \"version\" FROM \"flyway_history_data_plugin\" WHERE \"type\" = 'SQL'")) {
            assertTrue(rs.next());
            assertEquals("1", rs.getString("version"));
        }
    }
}
