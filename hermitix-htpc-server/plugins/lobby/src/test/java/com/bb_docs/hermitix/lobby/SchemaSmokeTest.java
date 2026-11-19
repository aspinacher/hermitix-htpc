package com.bb_docs.hermitix.lobby;

import com.zaxxer.hikari.HikariConfig;
import com.zaxxer.hikari.HikariDataSource;
import org.flywaydb.core.Flyway;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;

import javax.sql.DataSource;
import java.sql.Connection;
import java.sql.ResultSet;
import java.sql.Statement;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertTrue;

/** V1 lobby schema 在 H2（方言中立）上的迁移冒烟：建表 + 模板种子 + AUTO_INCREMENT journal。 */
class SchemaSmokeTest {

    private HikariDataSource dataSource;

    private DataSource fresh() {
        String tag = UUID.randomUUID().toString().replace("-", "");
        HikariConfig config = new HikariConfig();
        config.setJdbcUrl("jdbc:h2:mem:" + tag + ";DB_CLOSE_DELAY=-1");
        config.setUsername("sa");
        config.setPassword("");
        config.setMaximumPoolSize(4);
        config.setPoolName("lobby-smoke-" + tag);
        dataSource = new HikariDataSource(config);
        return dataSource;
    }

    @AfterEach
    void tearDown() {
        if (dataSource != null) {
            dataSource.close();
        }
    }

    @Test
    void v1MigrationCreatesSchemaAndSeedsTemplates() throws Exception {
        DataSource ds = fresh();
        Flyway.configure(Thread.currentThread().getContextClassLoader()).dataSource(ds)
                .locations("classpath:db/migration")
                .baselineOnMigrate(true)
                .baselineVersion("0")
                .table("flyway_schema_history_lobby")
                .load()
                .migrate();
        try (Connection connection = ds.getConnection(); Statement st = connection.createStatement()) {
            assertTrue(count(st, "SELECT COUNT(*) FROM hermitix_lobby.games") == 0, "games 空表");
            assertTrue(count(st, "SELECT COUNT(*) FROM hermitix_lobby.emulator_profile_templates") > 30, "模板种子应 ~40 条");
            assertTrue(count(st, "SELECT COUNT(*) FROM hermitix_lobby.app_settings") == 1, "registration_open 种子");
            assertTrue(count(st, "SELECT COUNT(*) FROM hermitix_lobby.game_tags") == 0, "game_tags 空表");
            st.executeUpdate("INSERT INTO hermitix_lobby.sync_journal(user_id, entity, entity_id, op, version, payload) VALUES (7, 'game', 'g1', 'upsert', 1, '{}')");
            ResultSet rs = st.executeQuery("SELECT id, user_id FROM hermitix_lobby.sync_journal");
            assertTrue(rs.next(), "journal 自增 id");
            assertTrue(rs.getLong("id") == 1, "首个 journal id=1");
            assertTrue(rs.getLong("user_id") == 7, "user_id 落库");
            rs.close();
            st.executeUpdate("INSERT INTO hermitix_lobby.games(id, user_id, title, normalized_title, version, updated_at) VALUES ('g2', 7, 'T', 't', 1, CURRENT_TIMESTAMP(6))");
            ResultSet back = st.executeQuery("SELECT id, user_id, title, normalized_title, version, deleted, updated_at FROM hermitix_lobby.games WHERE id = 'g2'");
            assertTrue(back.next(), "games 行可读回");
            assertTrue("T".equals(back.getString("title")), "title 回读");
            assertTrue(!back.getBoolean("deleted"), "deleted 默认 false");
            back.close();
        }
    }

    private static long count(Statement st, String sql) throws Exception {
        try (ResultSet rs = st.executeQuery(sql)) {
            return rs.next() ? rs.getLong(1) : -1;
        }
    }
}