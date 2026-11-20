package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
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

/** AuthPlugin 启动：配置读取 → mapper 注册断言 → Flyway → 路由/服务/健康注册；stop 反注册。 */
class AuthPluginStartTest {

    @Test
    @DisplayName("正常启动：17 路由登记、AuthService 注册、健康 UP、迁移建表+种子；stop 反注册")
    void startRegistersEverything() throws Exception {
        String tag = H2DataSupport.uniqueTag();
        H2DataSupport.TestDataAccess data = H2DataSupport.rawMigrated(tag);
        TestPluginContext ctx = new TestPluginContext(AuthPlugin.PLUGIN_ID, AuthTestSupport.settings());
        ctx.withService(DataAccess.class, data);

        AuthPlugin plugin = new AuthPlugin();
        plugin.start(ctx);

        assertNotNull(plugin.service());
        assertEquals(17, ctx.routerRef().routes().size(),
                "register/login/refresh/logout/password/me/sessions/sessions-id/pair/pair-id/pair-bind/login_remember/auto_login/users-role/users-disabled/users-reset");
        assertNotNull(ctx.services().get(AuthService.class));
        assertEquals(1, ctx.healthChecks().size());
        assertEquals("auth", ctx.healthChecks().get(0).name());

        // history 表（插件命名空间独立固定名）：一条 SQL 迁移（H2 标识符折叠大写，小写表名须带引号，CP-3 同款）
        String historySql = "SELECT " + quoted("version") + ", " + quoted("type") + " FROM "
                + quoted("flyway_schema_history_auth_plugin") + " WHERE " + quoted("type") + " = 'SQL'";
        try (Connection connection = data.dataSource().getConnection();
                Statement statement = connection.createStatement();
                ResultSet rs = statement.executeQuery(historySql)) {
            assertTrue(rs.next());
            assertEquals("1", rs.getString("version"));
            assertEquals("1", rs.getString("version"));
            assertTrue(rs.next(), "V2 audit 种子迁移存在（T-11）");
            assertEquals("2", rs.getString("version"));
            assertFalse(rs.next(), "只有 V1/V2 两条 SQL 迁移");
        }

        // 种子角色存在
        try (Connection connection = data.dataSource().getConnection();
                Statement statement = connection.createStatement();
                ResultSet rs = statement.executeQuery(
                        "SELECT COUNT(*) FROM roles WHERE name IN ('admin', 'user')")) {
            assertTrue(rs.next());
            assertEquals(2, rs.getInt(1));
        }

        // 健康探针
        HealthCheck health = ctx.healthChecks().get(0);
        HealthResult result = health.check();
        assertEquals(State.UP, result.state());

        // 路由真调一次 register（text block 构造 JSON body，禁反斜杠转义）
        TestRouter.Route register = ctx.routerRef().route("POST", "/api/auth/register");
        TestHttpExchange registerExchange = TestHttpExchange.json("POST", "/api/auth/register",
                """
                {"username": "carol", "password": "passw0rd123"}
                """, Map.of());
        register.handler().handle(registerExchange);
        assertEquals(201, registerExchange.captured().status(), "register 返回 201 信封");


        // 登录走事件总线（TestEventBus 记录 UserLoggedIn）
        TestRouter.Route login = ctx.routerRef().route("POST", "/api/auth/login");
        login.handler()
                .handle(TestHttpExchange.json("POST", "/api/auth/login",
                        """
                        {"username": "carol", "password": "passw0rd123", "device": "pc-1"}
                        """, Map.of()));
        assertEquals(1, ctx.eventsRef().published().size());
        assertTrue(ctx.eventsRef().published().get(0)
                instanceof com.bb_docs.hermitix.server.api.event.ServerEvent.UserLoggedIn);

        plugin.stop();
        assertNull(plugin.service());
        assertFalse(ctx.services().containsKey(AuthService.class));
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("缺 jwt-secret：start 快速失败 ApiException(INTERNAL)")
    void missingSecretFailsFast() {
        Map<String, String> settings = AuthTestSupport.settings();
        settings.remove("jwt-secret");
        TestPluginContext ctx = new TestPluginContext(AuthPlugin.PLUGIN_ID, settings);
        H2DataSupport.TestDataAccess data = H2DataSupport.migrated(H2DataSupport.uniqueTag());
        ctx.withService(DataAccess.class, data);
        AuthPlugin plugin = new AuthPlugin();
        ApiException failure = assertThrows(ApiException.class, () -> plugin.start(ctx));
        assertEquals(ErrorCode.INTERNAL, failure.code());
        assertTrue(failure.getMessage().contains("jwt-secret"));
        assertNull(plugin.service());
        AuthTestSupport.close(data);
    }

    @Test
    @DisplayName("无 DataAccess 服务：start 快速失败 ApiException(INTERNAL)")
    void missingDataAccessFailsFast() {
        Map<String, String> settings = AuthTestSupport.settings();
        TestPluginContext ctx = new TestPluginContext(AuthPlugin.PLUGIN_ID, settings);
        AuthPlugin plugin = new AuthPlugin();
        ApiException failure = assertThrows(ApiException.class, () -> plugin.start(ctx));
        assertEquals(ErrorCode.INTERNAL, failure.code());
    }

    private static String quoted(String identifier) {
        StringBuilder sb = new StringBuilder(identifier.length() + 2);
        sb.append('"').append(identifier).append('"');
        return sb.toString();
    }
}
