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
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.function.Consumer;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;

/**
 * 第292轮：GET /api/storage/local/object 数据面——认证（401/403 全 guard 链）、
 * 200 字节+Content-Type、404（配置不存在/对象不存在）、400（缺参）、422（非 LOCAL/键非法）、
 * 与 profiles 管理路由互不遮蔽。夹具自含（StorageBindingEndpointsTest 同款形态 + query/raw 捕获）。
 */
class LocalObjectEndpointsTest {

    private StorageH2DataAccess data;
    private StorageProfiles profiles;
    private TestAuth auth;
    private TestContext ctx;
    private TestRouter router;

    @TempDir
    Path tempRoot;

    @BeforeEach
    void setUp() {
        data = StorageH2DataAccess.start();
        data.migrate(List.of(StorageH2DataAccess.MIGRATION_LOCATION), StorageH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(StorageProfileMapper.class));
        auth = new TestAuth();
        ctx = new TestContext(auth);
        router = new TestRouter();
        profiles = new StorageProfiles(data, ctx);
        LocalObjectEndpoints.register(router, ctx, profiles);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private String seedLocalProfile(String dirName) {
        StorageProfile p = new StorageProfile();
        p.setName("disk-" + UUID.randomUUID().toString().substring(0, 8));
        p.setScope(StorageProfile.SCOPE_GLOBAL);
        p.setType(StorageProfile.TYPE_LOCAL);
        p.setLocalPath(tempRoot.resolve(dirName).toString());
        return profiles.save("tester", null, p).getId();
    }

    private String seedS3Profile() {
        StorageProfile p = new StorageProfile();
        p.setName("s3-" + UUID.randomUUID().toString().substring(0, 8));
        p.setScope("domain:s3-test"); // 同测与 LOCAL 配置共存：global 唯一性限制下分 scope
        p.setEndpoint("http://rustfs:9000");
        p.setBucket("hermitix-media");
        return profiles.save("tester", null, p).getId();
    }

    private record Call(int status, ApiException error, String bodyText, String contentType, byte[] rawBody) {
    }

    private Call call(String method, String path, String query) {
        TestExchange exchange = new TestExchange(method, path, query);
        try {
            router.dispatch(exchange);
            TestExchange.Captured captured = exchange.captured();
            return new Call(captured.status(), null, captured.bodyText(), captured.contentType(), captured.body);
        } catch (ApiException failure) {
            return new Call(failure.httpStatus(), failure, null, null, null);
        } catch (Exception failure) {
            throw new RuntimeException(failure);
        }
    }

    // ---------------------------------------------------------------- cases

    @Test
    @DisplayName("admin 200：对象字节回传 + 按扩展名 Content-Type")
    void adminGetsObject() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        String profileId = seedLocalProfile("photos");
        Files.write(tempRoot.resolve("photos/pic.jpg"), "jpeg-bytes".getBytes(StandardCharsets.UTF_8));
        Call call = call("GET", "/api/storage/local/object",
                "profileId=" + profileId + "&key=pic.jpg");
        assertEquals(200, call.status());
        assertEquals("image/jpeg", call.contentType());
        assertArrayEquals("jpeg-bytes".getBytes(StandardCharsets.UTF_8), call.rawBody());
    }

    @Test
    @DisplayName("嵌套键 200：多级目录对象可读")
    void adminGetsNestedObject() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        String profileId = seedLocalProfile("nested");
        Path dir = tempRoot.resolve("nested/album/a1");
        Files.createDirectories(dir);
        Files.write(dir.resolve("photo.png"), "png".getBytes(StandardCharsets.UTF_8));
        Call call = call("GET", "/api/storage/local/object",
                "profileId=" + profileId + "&key=album/a1/photo.png");
        assertEquals(200, call.status());
        assertEquals("image/png", call.contentType());
    }

    @Test
    @DisplayName("无凭据 401 / 非 admin 403（真实 guard 链）")
    void authGate() {
        String profileId = seedLocalProfile("gate");
        String query = "profileId=" + profileId + "&key=x.bin";
        auth.withGuard(TestAuth.Guard.UNAUTHORIZED);
        Call unauthenticated = call("GET", "/api/storage/local/object", query);
        assertEquals(401, unauthenticated.status());
        assertEquals(ErrorCode.UNAUTHORIZED, unauthenticated.error().code());

        auth.withGuard(TestAuth.Guard.PASS);
        auth.withPrincipal(TestAuth.user("kid"));
        Call forbidden = call("GET", "/api/storage/local/object", query);
        assertEquals(403, forbidden.status());
        assertEquals(ErrorCode.FORBIDDEN, forbidden.error().code());
    }

    @Test
    @DisplayName("404：配置不存在 / 对象不存在")
    void notFoundSemantics() {
        auth.withPrincipal(TestAuth.admin("root"));
        String profileId = seedLocalProfile("nf");
        Call missingProfile = call("GET", "/api/storage/local/object",
                "profileId=no-such-id&key=x.bin");
        assertEquals(404, missingProfile.status());

        Call missingObject = call("GET", "/api/storage/local/object",
                "profileId=" + profileId + "&key=nope.bin");
        assertEquals(404, missingObject.status());
    }

    @Test
    @DisplayName("400：缺 profileId / key 参数")
    void missingParamsBadRequest() {
        auth.withPrincipal(TestAuth.admin("root"));
        assertEquals(400, call("GET", "/api/storage/local/object", "key=x.bin").status());
        assertEquals(400, call("GET", "/api/storage/local/object", "profileId=p1").status());
        assertEquals(400, call("GET", "/api/storage/local/object", "").status());
    }

    @Test
    @DisplayName("422：S3 配置走本地端点拒；键穿越（..）拒")
    void validationSemantics() {
        auth.withPrincipal(TestAuth.admin("root"));
        String s3Id = seedS3Profile();
        Call s3 = call("GET", "/api/storage/local/object",
                "profileId=" + s3Id + "&key=x.bin");
        assertEquals(422, s3.status());

        String localId = seedLocalProfile("valid");
        Call traversal = call("GET", "/api/storage/local/object",
                "profileId=" + localId + "&key=../evil");
        assertEquals(422, traversal.status());
        assertEquals(ErrorCode.VALIDATION, traversal.error().code());
    }

    @Test
    @DisplayName("local/object 路由与 profiles 管理路由共存（互不遮蔽）")
    void routeCoexistsWithProfilesRoutes() throws Exception {
        auth.withPrincipal(TestAuth.admin("root"));
        StorageEndpoints.register(router, ctx, profiles);
        String profileId = seedLocalProfile("coexist");
        Files.write(tempRoot.resolve("coexist/a.bin"), new byte[]{7});
        Call list = call("GET", "/api/storage/profiles", "");
        assertEquals(200, list.status());
        Call object = call("GET", "/api/storage/local/object",
                "profileId=" + profileId + "&key=a.bin");
        assertEquals(200, object.status());
    }

    // ---------------------------------------------------------------- test doubles

    /** 路由替身：first-match-wins（宿主 RoutePath 语义）+ 真实执行路由级中间件（401/403 全链路）。 */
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

    /** 交换替身：捕获 JSON 与 raw 响应；query 透传（withPathVars 就地重绑）。 */
    private static final class TestExchange implements HttpExchange {

        private final String method;
        private final String path;
        private final String query;
        private final Map<String, Object> attrs = new LinkedHashMap<>();
        private final Captured captured = new Captured();
        private Map<String, String> pathVars;

        TestExchange(String method, String path, String query) {
            this.method = method;
            this.path = path;
            this.query = query;
            this.pathVars = new LinkedHashMap<>();
        }

        @Override
        public HttpRequest request() {
            return new HttpRequest(method, path, query, Map.of("Content-Type", "application/json"),
                    pathVars, new byte[0]);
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
            return "local-object-test";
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
                this.body = body instanceof byte[] bytes ? bytes : String.valueOf(body).getBytes(StandardCharsets.UTF_8);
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

            String contentType() {
                return contentType;
            }

            String bodyText() {
                return body == null ? null : new String(body, StandardCharsets.UTF_8);
            }
        }
    }

    /** 上下文替身：AuthService 注册 + 默认 config（storage.local-root 空/public-base-url 缺省）。 */
    private static final class TestContext implements PluginContext {

        private final Map<Class<?>, Object> services = new LinkedHashMap<>();

        TestContext(AuthService auth) {
            services.put(AuthService.class, auth);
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
            throw new UnsupportedOperationException("endpoint test routes via explicit router");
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
        }

        @Override
        public AuthService auth() {
            return null;
        }
    }

    /** 认证替身：guard 直通或 401（StorageBindingEndpointsTest 同款形态）。 */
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
            throw new UnsupportedOperationException();
        }

        @Override
        public void setUserDisabled(String userId, boolean disabled) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void resetUserPassword(String userId, String newPassword) {
            throw new UnsupportedOperationException();
        }

        @Override
        public Principal authenticate(String token) {
            throw ApiException.unauthorized("token invalid");
        }

        @Override
        public void requirePermission(String permission) {
            throw new UnsupportedOperationException();
        }

        @Override
        public Principal current() {
            return principal;
        }
    }
}