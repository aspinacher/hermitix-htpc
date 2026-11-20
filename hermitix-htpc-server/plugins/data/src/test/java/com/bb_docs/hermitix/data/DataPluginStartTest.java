package com.bb_docs.hermitix.data;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.zaxxer.hikari.HikariDataSource;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.sql.ResultSet;
import java.sql.Statement;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** DataPlugin 启动：配置读取、Flyway 迁移、健康注册、失败快速失败、stop 释放。 */
class DataPluginStartTest {

    @Test
    @DisplayName("缺必填 jdbc-url：start 抛 ApiException(INTERNAL)")
    void missingJdbcUrlFailsFast() {
        DataPlugin plugin = new DataPlugin();
        ApiException failure = assertThrows(ApiException.class,
                () -> plugin.start(new FakePluginContext("data-plugin", Map.of("pool-maximum-size", "10"))));
        assertEquals(ErrorCode.INTERNAL, failure.code());
        assertTrue(failure.getMessage().contains("jdbc-url"), "实际: " + failure.getMessage());
        assertNull(plugin.data());
    }

    @Test
    @DisplayName("pool-maximum-size 非数字：start 抛 ApiException(INTERNAL)")
    void invalidPoolSizeFailsFast() {
        String tag = H2Support.uniqueTag();
        DataPlugin plugin = new DataPlugin();
        ApiException failure = assertThrows(ApiException.class,
                () -> plugin.start(new FakePluginContext("data-plugin", Map.of(
                        "jdbc-url", H2Support.memUrl(tag),
                        "pool-maximum-size", "abc"))));
        assertEquals(ErrorCode.INTERNAL, failure.code());
        assertTrue(failure.getMessage().contains("pool-maximum-size"), "实际: " + failure.getMessage());
    }

    @Test
    @DisplayName("jdbc-url 不可达：start 抛 ApiException(INTERNAL) 且带原因")
    void unreachableJdbcUrlFailsFast() {
        DataPlugin plugin = new DataPlugin();
        ApiException failure = assertThrows(ApiException.class,
                () -> plugin.start(new FakePluginContext("data-plugin",
                        Map.of("jdbc-url", "jdbc:h2:"))));
        assertEquals(ErrorCode.INTERNAL, failure.code());
        assertNotNull(failure.getMessage());
        assertNull(plugin.data());
    }

    @Test
    @DisplayName("正常启动：建池 + V1 迁移 + 健康 UP；stop 后池关闭")
    void startInitializesMigrationsAndHealth() throws Exception {
        String tag = H2Support.uniqueTag();
        DataPlugin plugin = new DataPlugin();
        FakePluginContext ctx = new FakePluginContext("data-plugin", Map.of(
                "jdbc-url", H2Support.memUrl(tag),
                "pool-maximum-size", "4",
                "flyway-locations", "classpath:db/migration"));
        plugin.start(ctx);

        com.bb_docs.hermitix.server.api.spi.DataAccess access = plugin.data();
        assertNotNull(access);
        com.zaxxer.hikari.HikariDataSource pool = (com.zaxxer.hikari.HikariDataSource) access.dataSource();
        assertEquals(4, pool.getMaximumPoolSize());

        // history 表（插件命名空间派生）：flyway_schema_history_data_plugin，含一条 SQL 迁移
        try (Connection connection = access.dataSource().getConnection();
                Statement statement = connection.createStatement();
                ResultSet rs = statement.executeQuery(
                        "SELECT \"version\" FROM \"flyway_schema_history_data_plugin\" WHERE \"type\" = 'SQL'")) {
            assertTrue(rs.next());
            assertEquals("1", rs.getString("version"));
            assertFalse(rs.next(), "只有一条 SQL 迁移");
        }

        // 健康探针
        assertEquals(1, ctx.healthChecks().size());
        HealthCheck health = ctx.healthChecks().get(0);
        assertEquals("data", health.name());
        HealthResult result = health.check();
        assertEquals(State.UP, result.state());
        assertEquals(4, result.metrics().get("maximum"));

        HikariDataSource ds = (HikariDataSource) access.dataSource();
        plugin.stop();
        assertNull(plugin.data());
        assertFalse(ds.isRunning(), "stop 后连接池应关闭");
    }
}
