package com.bb_docs.hermitix.console;

import com.bb_docs.hermitix.console.mapper.AppSettingMapper;
import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.RoutePath;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.function.Consumer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * 应用标题端点：GET /api/public/app-title 公开读（无鉴权中间件，登录页可用）；
 * PUT /api/admin/app-title admin-only（guard 范式同 StorageEndpoints：admin 放行 / 非 admin 403 / 无凭据 401 / 空标题 422）。
 * 测试夹具自含（storage StorageBindingEndpointsTest 同款形态：路由替身真实执行路由级中间件）。
 */
class AppTitleEndpointsTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    private ConsoleH2DataAccess data;
    private AppTitleService titles;
    private TestAuth auth;
    private TestRouter router;

    @BeforeEach
    void setUp() {
        data = ConsoleH2DataAccess.start();
        data.migrate(List.of(ConsoleH2DataAccess.MIGRATION_LOCATION), ConsoleH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(AppSettingMapper.class));
        auth = new TestAuth();
        router = new TestRouter();
        titles = new AppTitleService(data);
        AppTitleEndpoints.register(router, new TestContext(auth), titles);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private record Call(int status, ApiException error, String bodyText) {
    }

    private Call call(String method, String path, String bodyText) {
        TestExchange exchange = new TestExchange(method, path, bodyText);
        try {
            router.dispatch(exchange);
            return new Call(exchange.captured().status(), null, exchange.captured().bodyText());
        } catch (ApiException failure) {
            return new Call(failure.httpStatus(), failure, null);
        } catch (Exception failure) {
            throw new RuntimeException(failure);
        }
    }

    private Call get(String path) {
        return call("GET", path, null);
    }

    private Call putTitle(String path, String bodyText) {
        return call("PUT", path, bodyText);
    }

    private JsonNode json(Call call) throws Exception {
        return JSON.readTree(call.bodyText());
    }

    @Test
    @DisplayName("public GET：无凭据 200 返回默认标题（登录页未登录态可用）")
    void publicGetWithoutCredentials() throws Exception {
        Call call = get("/api/public/app-title");
        assertEquals(200, call.status());
        assertEquals("Hermitix HTPC", json(call).path("title").asText());
    }

    @Test
    @DisplayName("public GET：admin 保存后读回新标题")
    void publicGetReflectsSavedTitle() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        Call saved = putTitle("/api/admin/app-title", "{\"title\":\"我的媒体库\"}");
        assertEquals(200, saved.status());
        assertEquals("我的媒体库", json(saved).path("title").asText());
        Call read = get("/api/public/app-title");
        assertEquals(200, read.status());
        assertEquals("我的媒体库", json(read).path("title").asText());
    }

    @Test
    @DisplayName("admin PUT：非 admin 403")
    void adminPutForbiddenForNonAdmin() {
        auth.withPrincipal(TestAuth.user("member"));
        Call call = putTitle("/api/admin/app-title", "{\"title\":\"x\"}");
        assertEquals(403, call.status());
        assertEquals(ErrorCode.FORBIDDEN, call.error().code());
    }

    @Test
    @DisplayName("admin PUT：无凭据 401（guard 拦截）")
    void adminPutUnauthorizedWithoutToken() {
        auth.withGuard(TestAuth.Guard.UNAUTHORIZED);
        Call call = putTitle("/api/admin/app-title", "{\"title\":\"x\"}");
        assertEquals(401, call.status());
        assertEquals(ErrorCode.UNAUTHORIZED, call.error().code());
    }

    @Test
    @DisplayName("admin PUT：空标题 422（VALIDATION）且不落库")
    void adminPutRejectsEmptyTitle() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        Call call = putTitle("/api/admin/app-title", "{\"title\":\"  \"}");
        assertEquals(422, call.status());
        assertEquals(ErrorCode.VALIDATION, call.error().code());
        Call read = get("/api/public/app-title");
        assertEquals("Hermitix HTPC", json(read).path("title").asText());
    }

    @Test
    @DisplayName("admin PUT：非法 JSON 400")
    void adminPutRejectsBadJson() {
        auth.withPrincipal(TestAuth.admin("root"));
        Call call = putTitle("/api/admin/app-title", "not-json");
        assertEquals(400, call.status());
        assertEquals(ErrorCode.BAD_REQUEST, call.error().code());
    }

    /* ================= 测试替身（storage StorageBindingEndpointsTest 同款形态，web-console 自含版） ================= */

    private static final class TestRouter implements Router {

        private record Route(String method, String template, Middleware middleware, HttpHandler handler) {
        }

        private final List<Route> routes = new java.util.ArrayList<>();

        private Router add(String method, String template, Middleware middleware, HttpHandler handler) {
            routes.add(new Route(method, template, middleware, handler));
            return this;
        }

        @Override
        public Router get(String path, HttpHandler handler) {
            return add("GET", path, null, handler);
        }

        @Override
        public Router post(String path, HttpHandler handler) {
            return add("POST", path, null, handler);
        }

        @Override
        public Router put(String path, HttpHandler handler) {
            return add("PUT", path, null, handler);
        }

        @Override
        public Router delete(String path, HttpHandler handler) {
            return add("DELETE", path, null, handler);
        }

        @Override
        public Router ws(String path, WsHandler handler) {
            return this;
        }

        @Override
        public Router use(Middleware middleware) {
            return this;
        }

        @Override
        public Router get(String path, Middleware middleware, HttpHandler handler) {
            return add("GET", path, middleware, handler);
        }

        @Override
        public Router post(String path, Middleware middleware, HttpHandler handler) {
            return add("POST", path, middleware, handler);
        }

        @Override
        public Router put(String path, Middleware middleware, HttpHandler handler) {
            return add("PUT", path, middleware, handler);
        }

        @Override
        public Router delete(String path, Middleware middleware, HttpHandler handler) {
            return add("DELETE", path, middleware, handler);
        }

        void dispatch(HttpExchange exchange) throws Exception {
            String path = exchange.request().path();
            String method = exchange.request().method();
            boolean pathMatched = false;
            for (Route route : routes) {
                Optional<Map<String, String>> vars = RoutePath.match(route.template(), path);
                if (vars.isEmpty()) {
                    continue;
                }
                pathMatched = true;
                if (!route.method().equals(method)) {
                    continue;
                }
                HttpExchange bound = exchange.withPathVars(vars.get());
                if (route.middleware() != null) {
                    route.middleware().handle(bound, chain -> route.handler().handle(bound));
                } else {
                    route.handler().handle(bound);
                }
                return;
            }
            if (pathMatched) {
                throw new ApiException(ErrorCode.METHOD_NOT_ALLOWED, "method not allowed: " + method + " " + path);
            }
            throw new ApiException(ErrorCode.NOT_FOUND, "path not found: " + path);
        }
    }

    /** 交换替身：捕获 JSON 响应；支持请求体（PUT JSON 用例）。 */
    private static final class TestExchange implements HttpExchange {

        private final String method;
        private final String path;
        private final Map<String, Object> attrs = new LinkedHashMap<>();
        private final Captured captured = new Captured();
        private Map<String, String> pathVars;

        TestExchange(String method, String path, String bodyText) {
            this.method = method;
            this.path = path;
            this.pathVars = new LinkedHashMap<>();
            this.body = bodyText == null ? new byte[0] : bodyText.getBytes(StandardCharsets.UTF_8);
        }

        private byte[] body;

        @Override
        public HttpRequest request() {
            Map<String, String> headers = new LinkedHashMap<>();
            headers.put("Content-Type", "application/json");
            return new HttpRequest(method, path, "", headers, pathVars, body);
        }

        @Override
        public HttpResponse response() {
            return captured;
        }

        @Override
        @SuppressWarnings("unchecked")
        public <T> T attr(String key, Class<T> type) {
            return (T) attrs.get(key);
        }

        @Override
        public void attr(String key, Object value) {
            attrs.put(key, value);
        }

        @Override
        public String traceId() {
            return "app-title-test";
        }

        @Override
        public HttpExchange withPathVars(Map<String, String> newVars) {
            this.pathVars = new LinkedHashMap<>(newVars);
            return this;
        }

        Captured captured() {
            return captured;
        }

        static final class Captured implements HttpResponse {

            private int status;
            private String contentType;
            private byte[] body;

            @Override
            public void json(int status, Object body) {
                this.status = status;
                this.contentType = "application/json; charset=utf-8";
                if (body instanceof byte[] bytes) {
                    this.body = bytes;
                    return;
                }
                try {
                    this.body = JSON.writeValueAsBytes(body);
                } catch (Exception failure) {
                    throw new IllegalStateException("failed to serialize test response", failure);
                }
            }

            @Override
            public void raw(int status, String contentType, byte[] body) {
                this.status = status;
                this.contentType = contentType;
                this.body = body;
            }

            @Override
            public void noContent() {
                this.status = 204;
                this.contentType = null;
                this.body = null;
            }

            int status() {
                return status;
            }

            String bodyText() {
                return body == null ? null : new String(body, StandardCharsets.UTF_8);
            }
        }
    }

    /** 上下文替身：只装 AuthService（AppTitleEndpoints 仅惰性取 AuthService）。 */
    private static final class TestContext implements PluginContext {

        private final Map<Class<?>, Object> services = new LinkedHashMap<>();

        TestContext(AuthService auth) {
            services.put(AuthService.class, auth);
        }

        @Override
        public String pluginId() {
            return "web-console-plugin";
        }

        @Override
        public PluginDescriptor descriptor() {
            return new PluginDescriptor("web-console-plugin", "ConsolePlugin", "0.1.0", "bb_docs",
                    List.of(), "1.0.0");
        }

        @Override
        public Instant startedAt() {
            return Instant.now();
        }

        @Override
        public Router router() {
            return new TestRouter();
        }

        @Override
        public ConfigService config() {
            return new ConfigService() {
                @Override
                public Optional<String> get(String pluginId, String key) {
                    return Optional.empty();
                }

                @Override
                public String get(String pluginId, String key, String defaultValue) {
                    return defaultValue;
                }

                @Override
                public Map<String, String> namespace(String pluginId) {
                    return Map.of();
                }

                @Override
                public AutoCloseable onChange(String pluginId, Runnable listener) {
                    return () -> {
                    };
                }
            };
        }

        @Override
        @SuppressWarnings("unchecked")
        public <T> T service(Class<T> spiType) {
            return (T) services.get(spiType);
        }

        @Override
        public void registerService(Class<?> spiType, Object implementation) {
            services.put(spiType, implementation);
        }

        @Override
        public void unregisterService(Class<?> spiType) {
            services.remove(spiType);
        }

        @Override
        public EventBus events() {
            return new EventBus() {
                @Override
                public <E extends ServerEvent> void publish(E event) {
                    // no-op
                }

                @Override
                public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, Consumer<E> listener) {
                    return () -> {
                    };
                }
            };
        }

        @Override
        public void registerHealth(HealthCheck check) {
            // no-op for tests
        }

        @Override
        public AuthService auth() {
            return service(AuthService.class);
        }
    }

    /** 认证替身：guard 直通或 401；Principal 可设（admin/user 角色）。 */
    private static final class TestAuth implements AuthService {

        enum Guard {
            PASS,
            UNAUTHORIZED
        }

        private Guard guard = Guard.PASS;
        private Principal principal;

        void withGuard(Guard value) {
            this.guard = value;
        }

        void withPrincipal(Principal value) {
            this.principal = value;
        }

        static Principal admin(String username) {
            return new Principal("u-" + username, username, Set.of("admin"), Set.of(), "dev-test");
        }

        static Principal user(String username) {
            return new Principal("u-" + username, username, Set.of("user"), Set.of(), "dev-test");
        }

        @Override
        public Middleware guard() {
            return (exchange, chain) -> {
                if (guard == Guard.UNAUTHORIZED) {
                    throw ApiException.unauthorized("token invalid");
                }
                chain.proceed(exchange);
            };
        }

        @Override
        public void setUserRole(String userId, String role) {
            throw new UnsupportedOperationException("app-title tests do not need this");
        }

        @Override
        public void setUserDisabled(String userId, boolean disabled) {
            throw new UnsupportedOperationException("app-title tests do not need this");
        }

        @Override
        public void resetUserPassword(String userId, String newPassword) {
            throw new UnsupportedOperationException("app-title tests do not need this");
        }

        @Override
        public Principal authenticate(String token) {
            throw ApiException.unauthorized("token invalid");
        }

        @Override
        public void requirePermission(String permission) {
            throw new UnsupportedOperationException("app-title tests do not need this");
        }

        @Override
        public Principal current() {
            return principal;
        }
    }
}
