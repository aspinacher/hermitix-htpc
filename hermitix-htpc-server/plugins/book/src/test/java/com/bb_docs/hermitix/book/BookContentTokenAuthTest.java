package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.MiddlewareChain;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;
import com.sun.net.httpserver.HttpServer;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicBoolean;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * 第292轮（主会话扩范围②）：GET /api/books/{id}/content 的 ?token= 查询串认证。
 *
 * <p>真值核验：BookGuard.guard() 本就带 MusicGuard 同形 ?token= 分支（auth.authenticate(queryToken)
 * → PRINCIPAL_ATTR 绑定 → 放行；无凭据 401），/content 路由注册于该 guard 之下——本测试以
 * guard 级测试矩阵把该生产路径钉死：?token= 200 / 无 token 401 / 错 token 401 / Bearer 头路径不变 /
 * token 携带身份（属主隔离不破）。背景：PDF 阅读器 iframe 直连同源带鉴权 URL（CSP default-src
 * 'self' 下 blob iframe 被拦的既有缺陷修复路径；裁决=URL 通道不改 CSP）。
 *
 * <p>审计纪律：token 只经 URL 通道，不落任何日志（审计日志仅记 path 纪律保持——本测试与端点实现
 * 均不记录查询串）。
 *
 * <p>200 断言夹具：JDK HttpServer 进程内假 S3（零新增依赖）+ 真实 BookStorage 指向它——
 * storage.get 真实读到字节，content 端点全路径完成（200 + PDF 字节 + content-type）。
 */
class BookContentTokenAuthTest {

    private static final byte[] PDF_BYTES =
            "%PDF-1.7\nfake pdf body for round-292 token auth test".getBytes(StandardCharsets.ISO_8859_1);
    private static final String OBJECT_KEY = "books/u1/t292-content.pdf";
    private static final String BUCKET = "hermitix-media";

    /** 进程内假 S3（JDK HttpServer，零新增依赖）：只服务固定键字节；HEAD bucket 供 ensureBucket 探测。 */
    private static final class FakeS3 implements AutoCloseable {
        private final HttpServer server;
        private final int port;
        private final Map<String, byte[]> objects = new ConcurrentHashMap<>();

        FakeS3() throws Exception {
            server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
            port = server.getAddress().getPort();
            server.createContext("/", exchange -> {
                String method = exchange.getRequestMethod();
                String path = exchange.getRequestURI().getPath();
                if ("HEAD".equals(method) && ("/" + BUCKET).equals(path)) {
                    exchange.sendResponseHeaders(200, -1); // ensureBucket：桶存在
                    exchange.close();
                    return;
                }
                if ("GET".equals(method) && path.startsWith("/" + BUCKET + "/")) {
                    byte[] body = objects.get(path.substring(("/" + BUCKET + "/").length()));
                    if (body == null) {
                        exchange.sendResponseHeaders(404, -1);
                        exchange.close();
                        return;
                    }
                    exchange.getResponseHeaders().set("Content-Type", "application/octet-stream");
                    exchange.sendResponseHeaders(200, body.length);
                    try (java.io.OutputStream out = exchange.getResponseBody()) {
                        out.write(body);
                    }
                    return;
                }
                exchange.sendResponseHeaders(404, -1);
                exchange.close();
            });
            server.start();
        }

        int port() {
            return port;
        }

        @Override
        public void close() {
            server.stop(0);
        }
    }

    /** token 表 AuthService：?token= 与 Bearer 共用同一校验面；未知 token → 401（auth-plugin 语义同例）。 */
    private static final class TokenAuthService implements AuthService {
        private final Map<String, Principal> tokens = new HashMap<>();
        private Principal bound;

        TokenAuthService() {
            tokens.put("t292-good-u1", new Principal("u1", "u1", Set.of(), Set.of(), "test-device"));
            tokens.put("t292-good-u2", new Principal("u2", "u2", Set.of(), Set.of(), "test-device"));
        }

        @Override
        public Middleware guard() {
            return (exchange, chain) -> {
                String header = exchange.request().header("Authorization");
                if (header != null && header.startsWith("Bearer ")) {
                    bound = authenticate(header.substring("Bearer ".length()).trim());
                }
                chain.proceed(exchange);
            };
        }

        @Override
        public Principal authenticate(String token) {
            Principal principal = tokens.get(token);
            if (principal == null) {
                throw ApiException.unauthorized("token 无效或已过期");
            }
            return principal;
        }

        @Override
        public Principal current() {
            return bound;
        }

        @Override
        public void setUserRole(String userId, String role) {
            throw new UnsupportedOperationException("content token 测试不需要");
        }

        @Override
        public void setUserDisabled(String userId, boolean disabled) {
            throw new UnsupportedOperationException("content token 测试不需要");
        }

        @Override
        public void resetUserPassword(String userId, String newPassword) {
            throw new UnsupportedOperationException("content token 测试不需要");
        }

        @Override
        public void requirePermission(String permission) {
            throw new UnsupportedOperationException("content token 测试不需要");
        }
    }

    /** ConfigService：book-plugin 命名空间指向假 S3（BookConfig.load 读 s3.* 配置）。 */
    private record FakeConfigService(Map<String, String> settings) implements ConfigService {
        @Override
        public Optional<String> get(String pluginId, String key) {
            return Optional.ofNullable(settings.get(key));
        }

        @Override
        public String get(String pluginId, String key, String defaultValue) {
            return settings.getOrDefault(key, defaultValue);
        }

        @Override
        public Map<String, String> namespace(String pluginId) {
            return settings;
        }

        @Override
        public AutoCloseable onChange(String pluginId, Runnable listener) {
            return () -> {
            };
        }
    }

    private BookH2DataAccess data;
    private BookTestRouter router;
    private FakeS3 fakeS3;
    private BookStorage storage;
    private TokenAuthService auth;
    private Middleware guard;
    private HttpHandler handler;
    private String bookId;

    @BeforeEach
    void setUp() throws Exception {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        fakeS3 = new FakeS3();
        fakeS3.objects.put(OBJECT_KEY, PDF_BYTES);
        BookConfig cfg = BookConfig.load(new FakeConfigService(Map.of(
                "s3.endpoint", "http://127.0.0.1:" + fakeS3.port(),
                "s3.path-style", "true",
                "s3.bucket", BUCKET,
                "s3.access-key", "test",
                "s3.secret-key", "test",
                "s3.region", "us-east-1")), "book-plugin");
        storage = new BookStorage(cfg);
        auth = new TokenAuthService();
        bookId = insert("u1", "三体");
        router = new BookTestRouter();
        BookEndpoints.register(router,
                new BookEndpoints.Ctx(data, cfg, storage, auth, null, key -> {
                }));
        guard = BookGuard.guard(auth);
        handler = router.route("GET", "/api/books/{id}/content").handler();
        assertNotNull(handler, "路由必须注册: GET /api/books/{id}/content");
    }

    @AfterEach
    void tearDown() {
        if (storage != null) {
            storage.close();
        }
        if (fakeS3 != null) {
            fakeS3.close();
        }
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("?token= 有效 → 200 + PDF 字节 + content-type（guard ?token= 分支→身份绑定→content 全路径）")
    void contentWithValidTokenQueryReturns200() throws Exception {
        BookTestExchange ex = exchange("token=t292-good-u1", null);
        guard.handle(ex, chain -> handler.handle(ex));
        BookTestExchange.CapturedResponse resp = (BookTestExchange.CapturedResponse) ex.response();
        assertEquals(200, resp.status(), "?token= 通道放行（PDF iframe 直连同源带鉴权 URL）");
        assertArrayEquals(PDF_BYTES, (byte[]) resp.body(), "content = 对象字节（真实读回）");
        assertEquals("application/pdf", resp.contentType(), "content-type 由 book.format 派生");
    }

    @Test
    @DisplayName("无 token → 401（不触达业务链）")
    void contentWithoutTokenIs401() throws Exception {
        BookTestExchange ex = exchange(null, null);
        AtomicBoolean reached = new AtomicBoolean();
        // 终端链：guard 若放行 → 记录并进入业务 handler（本用例 guard 应在 401 处短路，链不触达）。
        // MiddlewareChain 缝语义：lambda 参数 = guard 调 proceed 时传入的 HttpExchange（MusicGuard/BookGuard 同例）。
        MiddlewareChain recordAndProceed = next -> {
            reached.set(true);
            handler.handle(next);
        };
        ApiException failure = assertThrows(ApiException.class, () -> guard.handle(ex, recordAndProceed));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertFalse(reached.get(), "无凭据不得触达业务链");
    }

    @Test
    @DisplayName("错 token → 401（不触达业务链）")
    void contentWithWrongTokenIs401() throws Exception {
        BookTestExchange ex = exchange("token=t292-bad", null);
        AtomicBoolean reached = new AtomicBoolean();
        MiddlewareChain recordAndProceed = next -> {
            reached.set(true);
            handler.handle(next);
        };
        ApiException failure = assertThrows(ApiException.class, () -> guard.handle(ex, recordAndProceed));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertFalse(reached.get(), "错凭据不得触达业务链");
    }

    @Test
    @DisplayName("Bearer 头路径不变：Bearer 有效 → 200 同字节；Bearer 错 → 401")
    void bearerPathUnchanged() throws Exception {
        BookTestExchange ok = exchange(null, "Bearer t292-good-u1");
        guard.handle(ok, chain -> handler.handle(ok));
        BookTestExchange.CapturedResponse resp = (BookTestExchange.CapturedResponse) ok.response();
        assertEquals(200, resp.status(), "Bearer 头路径语义不变");
        assertArrayEquals(PDF_BYTES, (byte[]) resp.body());

        BookTestExchange bad = exchange(null, "Bearer t292-bad");
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(bad, chain -> handler.handle(bad)));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
    }

    @Test
    @DisplayName("token 携带身份：u2 的 token 读 u1 的书 → 404（属主隔离不破）")
    void tokenCarriesIdentityForOwnership() throws Exception {
        BookTestExchange ex = exchange("token=t292-good-u2", null);
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(ex, chain -> handler.handle(ex)));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主=不可见=404（?token= 通道同口径）");
    }

    // ---------- 工具 ----------

    private BookTestExchange exchange(String query, String bearerHeader) {
        Map<String, String> headers =
                bearerHeader == null ? Map.of() : Map.of("Authorization", bearerHeader);
        return new BookTestExchange("GET", "/api/books/" + bookId + "/content",
                Map.of("id", bookId), query, null, headers);
    }

    private String insert(String userId, String title) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor("刘慈欣");
        b.setFormat("pdf");
        b.setObjectKey(OBJECT_KEY);
        b.setFileSize((long) PDF_BYTES.length);
        b.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(b);
        return b.getId();
    }
}