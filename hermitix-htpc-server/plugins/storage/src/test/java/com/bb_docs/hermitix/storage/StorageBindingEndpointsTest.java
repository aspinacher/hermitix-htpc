package com.bb_docs.hermitix.storage;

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
import com.bb_docs.hermitix.storage.mapper.StorageProfileMapper;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.function.Consumer;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * COM-03（IA §9.6 域绑定分区）：GET /api/storage/profiles/bindings 正反用例。
 * admin 放行 / 非 admin 403 / 无凭据 401；域级优先（scope=domain）/ global 兜底（isDefault=true）/
 * 无配置 null 行 / 停用域级回落 global；密钥脱敏（行形状钉死五字段）；与 profiles 管理路由互不遮蔽。
 *
 * <p>测试夹具自含（storage 包拿不到 fm 包的 package-private 测试替身）：路由替身会真实执行路由级
 * 中间件（FmTestRouter 跳过中间件，本类需要完整 guard 链覆盖 401/403）。
 */
class StorageBindingEndpointsTest {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 契约域清单（镜像 StorageBindingEndpoints.BOUND_DOMAINS；在此钉死字面量防无意漂移）。 */
    private static final List<String> EXPECTED_DOMAINS = List.of(
            "media-plugin", "music-plugin", "vision-plugin", "book-plugin",
            "docs-plugin", "learn-plugin", "storage-plugin");

    private StorageH2DataAccess data;
    private StorageProfiles profiles;
    private TestAuth auth;
    private TestContext ctx;
    private TestRouter router;

    @BeforeEach
    void setUp() {
        data = StorageH2DataAccess.start();
        data.migrate(List.of(StorageH2DataAccess.MIGRATION_LOCATION), StorageH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(StorageProfileMapper.class));
        auth = new TestAuth();
        ctx = new TestContext(auth);
        router = new TestRouter();
        profiles = new StorageProfiles(data, ctx);
        StorageBindingEndpoints.register(router, ctx, profiles);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private String insertProfile(String name, String scope, boolean enabled) {
        StorageProfile p = new StorageProfile();
        p.setId(UUID.randomUUID().toString());
        p.setName(name);
        p.setScope(scope);
        p.setEndpoint("http://rustfs:9000");
        p.setPublicEndpoint("http://10.110.120.10:19000");
        p.setBucket("hermitix-media");
        p.setAccessKey("ak-test");
        p.setSecretKey("sk-test-super-secret");
        p.setPathStyle(true);
        p.setEnabled(enabled);
        p.setCreatedBy("tester");
        p.setCreatedAt(LocalDateTime.now());
        p.setUpdatedAt(LocalDateTime.now());
        data.mapper(StorageProfileMapper.class).insert(p);
        return p.getId();
    }

    private record Call(int status, ApiException error, String bodyText) {
    }

    private Call call(String method, String path) {
        TestExchange exchange = new TestExchange(method, path);
        try {
            router.dispatch(exchange);
            return new Call(exchange.captured().status(), null, exchange.captured().bodyText());
        } catch (ApiException failure) {
            return new Call(failure.httpStatus(), failure, null);
        } catch (Exception failure) {
            throw new RuntimeException(failure);
        }
    }

    private JsonNode json(Call call) throws Exception {
        return JSON.readTree(call.bodyText());
    }

    private static JsonNode row(JsonNode bindings, String domain) {
        for (JsonNode r : bindings) {
            if (domain.equals(r.path("domain").asText())) {
                return r;
            }
        }
        throw new IllegalArgumentException("no binding row for domain: " + domain);
    }

    // ---------------------------------------------------------------- cases

    @Test
    @DisplayName("admin passes guard: 200 + one row per domain, global-only seed falls back with isDefault=true")
    void adminGetsBindingsWithGlobalFallback() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        String globalId = insertProfile("global-minio", StorageProfile.SCOPE_GLOBAL, true);
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(200, call.status());
        JsonNode body = json(call);
        assertEquals(EXPECTED_DOMAINS.size(), body.path("bindings").size());
        assertEquals(EXPECTED_DOMAINS.size(), body.path("count").asInt());
        for (int i = 0; i < EXPECTED_DOMAINS.size(); i++) {
            JsonNode r = body.path("bindings").get(i);
            assertEquals(EXPECTED_DOMAINS.get(i), r.path("domain").asText(), "domain order is contract");
            assertEquals("global", r.path("scope").asText());
            assertTrue(r.path("isDefault").asBoolean());
            assertEquals(globalId, r.path("profileId").asText());
            assertEquals("global-minio", r.path("profileName").asText());
        }
    }

    @Test
    @DisplayName("domain profile wins: scope=domain isDefault=false; other domains still global fallback")
    void domainProfileWinsOverGlobal() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        insertProfile("global-minio", StorageProfile.SCOPE_GLOBAL, true);
        String visionId = insertProfile("vision-oss", "domain:vision-plugin", true);
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(200, call.status());
        JsonNode bindings = json(call).path("bindings");
        JsonNode vision = row(bindings, "vision-plugin");
        assertEquals("domain", vision.path("scope").asText());
        assertFalse(vision.path("isDefault").asBoolean());
        assertEquals(visionId, vision.path("profileId").asText());
        assertEquals("vision-oss", vision.path("profileName").asText());
        JsonNode music = row(bindings, "music-plugin");
        assertEquals("global", music.path("scope").asText());
        assertTrue(music.path("isDefault").asBoolean());
    }

    @Test
    @DisplayName("no profiles at all: every row null-binding (isDefault=false), never fabricated")
    void noProfilesYieldsNullRows() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(200, call.status());
        JsonNode bindings = json(call).path("bindings");
        assertEquals(EXPECTED_DOMAINS.size(), bindings.size());
        for (JsonNode r : bindings) {
            assertTrue(r.path("profileId").isNull(), "profileId must be JSON null, got " + r.path("profileId"));
            assertTrue(r.path("profileName").isNull());
            assertTrue(r.path("scope").isNull());
            assertFalse(r.path("isDefault").asBoolean(true), "isDefault must exist and be false");
        }
    }

    @Test
    @DisplayName("disabled domain profile falls back to global (resolve enabled-filter semantics)")
    void disabledDomainProfileFallsBackToGlobal() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        insertProfile("global-minio", StorageProfile.SCOPE_GLOBAL, true);
        insertProfile("media-disabled", "domain:media-plugin", false);
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(200, call.status());
        JsonNode media = row(json(call).path("bindings"), "media-plugin");
        assertEquals("global", media.path("scope").asText());
        assertTrue(media.path("isDefault").asBoolean());
    }

    @Test
    @DisplayName("secrets never echoed: no accessKey/secretKey fields, no credential values in body")
    void secretsNeverEchoed() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        insertProfile("global-minio", StorageProfile.SCOPE_GLOBAL, true);
        insertProfile("docs-oss", "domain:docs-plugin", true);
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(200, call.status());
        String text = call.bodyText();
        assertFalse(text.contains("ak-test"), "access key value must never appear");
        assertFalse(text.contains("sk-test-super-secret"), "secret key value must never appear");
        assertFalse(text.contains("secretKey"), "secretKey field must not appear");
        assertFalse(text.contains("accessKey"), "accessKey field must not appear");
        for (JsonNode r : json(call).path("bindings")) {
            Set<String> keys = new LinkedHashSet<>();
            r.fieldNames().forEachRemaining(keys::add);
            assertEquals(Set.of("domain", "profileId", "profileName", "scope", "isDefault"), keys,
                    "row shape is the fe-batches contract: " + keys);
        }
    }

    @Test
    @DisplayName("non-admin principal rejected with 403 through the real guard chain")
    void nonAdminForbidden() {
        auth.withPrincipal(TestAuth.user("kid"));
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(403, call.status());
        assertNotNull(call.error());
        assertEquals(ErrorCode.FORBIDDEN, call.error().code());
    }

    @Test
    @DisplayName("missing credentials rejected with 401 before the role check")
    void noCredentialsUnauthorized() {
        auth.withGuard(TestAuth.Guard.UNAUTHORIZED);
        auth.withPrincipal(TestAuth.admin("root"));
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(401, call.status());
        assertNotNull(call.error());
        assertEquals(ErrorCode.UNAUTHORIZED, call.error().code());
    }

    @Test
    @DisplayName("guard passed but no bound principal rejected with 403")
    void missingPrincipalForbidden() {
        // no principal configured -> current() null
        Call call = call("GET", "/api/storage/profiles/bindings");
        assertEquals(403, call.status());
        assertNotNull(call.error());
        assertEquals(403, call.error().httpStatus());
    }

    @Test
    @DisplayName("bindings route coexists with profiles CRUD routes (no shadowing either way)")
    void routeCoexistsWithProfilesRoutes() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        insertProfile("global-minio", StorageProfile.SCOPE_GLOBAL, true);
        StorageEndpoints.register(router, ctx, profiles);
        Call list = call("GET", "/api/storage/profiles");
        assertEquals(200, list.status());
        assertEquals(1, json(list).path("profiles").size(), "profiles list route must stay reachable");
        Call bindings = call("GET", "/api/storage/profiles/bindings");
        assertEquals(200, bindings.status());
        assertEquals(EXPECTED_DOMAINS.size(), json(bindings).path("bindings").size());
    }

    // ---------------------------------------------------------------- test doubles

    /** 路由替身：first-match-wins（同宿主 RoutePath 语义）且真实执行路由级中间件（401/403 全链路）。 */
    private static final class TestRouter implements Router {

        private record Route(String method, String template, Middleware middleware, HttpHandler handler) {
        }

        private final ArrayList<Route> routes = new ArrayList<>();

        private Router add(String method, String path, Middleware middleware, HttpHandler handler) {
            routes.add(new Route(method, path, middleware, handler));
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

    /** 交换替身：捕获 JSON 响应（FmTestExchange 同款形态；withPathVars 就地重绑）。 */
    private static final class TestExchange implements HttpExchange {

        private final String method;
        private final String path;
        private final Map<String, Object> attrs = new LinkedHashMap<>();
        private final Captured captured = new Captured();
        private Map<String, String> pathVars;

        TestExchange(String method, String path) {
            this.method = method;
            this.path = path;
            this.pathVars = new LinkedHashMap<>();
        }

        @Override
        public HttpRequest request() {
            Map<String, String> headers = new LinkedHashMap<>();
            headers.put("Content-Type", "application/json");
            return new HttpRequest(method, path, "", headers, pathVars, new byte[0]);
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
            return "com03-test";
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

    /** 上下文替身：只装 AuthService + 路由（FmTestContext 同款形态，storage 包自含版）。 */
    private static final class TestContext implements PluginContext {

        private final Map<Class<?>, Object> services = new LinkedHashMap<>();
        private final TestRouter router;

        TestContext(AuthService auth) {
            services.put(AuthService.class, auth);
            this.router = new TestRouter();
        }

        @Override
        public String pluginId() {
            return "storage-plugin";
        }

        @Override
        public PluginDescriptor descriptor() {
            return new PluginDescriptor("storage-plugin", "StoragePlugin", "0.1.0", "bb_docs",
                    List.of(), "1.0.0");
        }

        @Override
        public Instant startedAt() {
            return Instant.now();
        }

        @Override
        public Router router() {
            return router;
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

    /** 认证替身：guard 直通或 401（FmTestAuthService 同款形态，storage 包自含版）。 */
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
            throw new UnsupportedOperationException("com03 tests do not need this");
        }

        @Override
        public void setUserDisabled(String userId, boolean disabled) {
            throw new UnsupportedOperationException("com03 tests do not need this");
        }

        @Override
        public void resetUserPassword(String userId, String newPassword) {
            throw new UnsupportedOperationException("com03 tests do not need this");
        }

        @Override
        public Principal authenticate(String token) {
            throw ApiException.unauthorized("token invalid");
        }

        @Override
        public void requirePermission(String permission) {
            throw new UnsupportedOperationException("com03 tests do not need this");
        }

        @Override
        public Principal current() {
            return principal;
        }
    }
}
