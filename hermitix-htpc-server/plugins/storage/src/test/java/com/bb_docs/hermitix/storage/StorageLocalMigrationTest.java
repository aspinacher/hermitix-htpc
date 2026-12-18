package com.bb_docs.hermitix.storage;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.sql.ResultSet;
import java.sql.Statement;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第292轮：V4 迁移（storage_profile 加 type/local_path + endpoint/bucket 放宽可空）。
 * H2（MODE=MySQL）真迁移 + Flyway 重放幂等（重复 migrate 应用 0 条）+ DEFAULT 回填语义 + 可空性。
 * MySQL8 双兼容口径：单语句 ALTER、无 IF NOT EXISTS（Flyway 一次性执行，book V6 同款通例；
 * H2 2.3.232 MODE=MySQL 语法实测通过，见 V4 文件头注释）。
 */
class StorageLocalMigrationTest {

    private StorageH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = StorageH2DataAccess.start();
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private void migrate() {
        data.migrate(List.of(StorageH2DataAccess.MIGRATION_LOCATION), StorageH2DataAccess.HISTORY_TABLE);
    }

    @Test
    @DisplayName("V1~V4 全量迁移在 H2(MODE=MySQL) 干净执行，type/local_path 列就位")
    void migrationsRunCleanly() throws Exception {
        migrate();
        try (Connection c = data.dataSource().getConnection(); Statement s = c.createStatement();
             ResultSet r = s.executeQuery(
"SELECT type, local_path FROM storage_profile WHERE 1=0")) {
            // 列存在性：查询编译通过即列存在（type/local_path；H2 元数据列名大写归一）
            assertEquals("TYPE", r.getMetaData().getColumnName(1).toUpperCase(java.util.Locale.ROOT));
            assertEquals("LOCAL_PATH", r.getMetaData().getColumnName(2).toUpperCase(java.util.Locale.ROOT));
        }
    }

    @Test
    @DisplayName("重放安全：重复 migrate 应用 0 条（Flyway history 幂等），数据不受损")
    void replayIsNoOp() throws Exception {
        migrate();
        try (Connection c = data.dataSource().getConnection(); Statement s = c.createStatement()) {
            s.execute("INSERT INTO storage_profile (id, name, scope, endpoint, bucket, path_style, enabled)"
                    + " VALUES ('seed-1', 'seed', 'global', 'http://x', 'b', TRUE, TRUE)");
        }
        var second = data.migrate(List.of(StorageH2DataAccess.MIGRATION_LOCATION), StorageH2DataAccess.HISTORY_TABLE);
        assertEquals(0, second.migrationsExecuted, "second migrate must apply 0 migrations");
        try (Connection c = data.dataSource().getConnection(); Statement s = c.createStatement();
             ResultSet r = s.executeQuery("SELECT type, local_path FROM storage_profile WHERE id='seed-1'")) {
            assertTrue(r.next());
            assertEquals("S3", r.getString("type"), "存量行回填 DEFAULT S3");
            assertNull(r.getString("local_path"), "存量行 local_path 为 NULL");
        }
    }

    @Test
    @DisplayName("DEFAULT 回填语义：不带 type 的插入行得 S3（与存量升级回填同机制）")
    void defaultBackfillSemantics() throws Exception {
        migrate();
        try (Connection c = data.dataSource().getConnection(); Statement s = c.createStatement()) {
            s.execute("INSERT INTO storage_profile (id, name, scope, endpoint, bucket, path_style, enabled, created_at, updated_at)"
                    + " VALUES ('seed-2', 'seed2', 'global', 'http://x', 'b', TRUE, TRUE, NULL, NULL)");
            ResultSet r = s.executeQuery("SELECT type FROM storage_profile WHERE id='seed-2'");
            assertTrue(r.next());
            assertEquals("S3", r.getString(1));
        }
    }

    @Test
    @DisplayName("endpoint/bucket 已放宽可空：LOCAL 形态（S3 字段 NULL）可写入读回")
    void endpointBucketNullableForLocal() throws Exception {
        migrate();
        try (Connection c = data.dataSource().getConnection(); Statement s = c.createStatement()) {
            s.execute("INSERT INTO storage_profile (id, name, scope, type, local_path, path_style, enabled)"
                    + " VALUES ('local-1', 'disk', 'global', 'LOCAL', 'D:/data/photos', TRUE, TRUE)");
            ResultSet r = s.executeQuery(
"SELECT endpoint, bucket, type, local_path FROM storage_profile WHERE id='local-1'");
            assertTrue(r.next());
            assertNull(r.getString("endpoint"));
            assertNull(r.getString("bucket"));
            assertEquals("LOCAL", r.getString("type"));
            assertEquals("D:/data/photos", r.getString("local_path"));
        }
    }
}