package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpRequest;
import com.bb_docs.hermitix.server.api.http.HttpResponse;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-11 上传白名单与双判端点测试（真实 H2 + BookEndpoints.upload handler）。
 * 白名单口径=需求文档卷R3b BOO-11（epub/pdf/cbz/txt/html/md；Won' MOBI/AZW3 拒收）。
 * 正例（过校验进入存储写入）以「非 ApiException」断言收口——测试环境无 S3，put 必失败，
 * 但失败形态是存储层 RuntimeException 而非 4xx 校验错（与 BookOwnershipTest 同口径）。
 * 顺序纪律断言：dedup 409 先于双判 422（幂等语义优先，既有契约不破）。
 */
class BookUploadFormatTest {

    private BookH2DataAccess data;
    private BookTestRouter router;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                new BookStorage(BookConfig.empty()), new BookTestAuthService(), null);
        BookEndpoints.register(router, ctx);
    }

    private static final byte[] PDF_BODY = "%PDF-1.7\nfake pdf body".getBytes(StandardCharsets.ISO_8859_1);

    @Test
    @DisplayName("白名单外格式拒收：mobi/azw3 → 400；缺 format → 400")
    void whitelistRejectsNonListed() throws Exception {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> upload("u1", "书", "mobi", PDF_BODY)).code(),
                "MOBI=Won' 必须 400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> upload("u1", "书", "azw3", PDF_BODY)).code(),
                "AZW3=Won' 必须 400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> uploadNoFormat("u1", "书", PDF_BODY)).code(),
                "缺 format=400");
    }

    @Test
    @DisplayName("双判不符 422：声明 epub 实为 pdf / 声明 pdf 实为 epub zip / cbz 与 epub 互斥 / 坏 zip")
    void sniffMismatchRejected() throws Exception {
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "甲", "epub", PDF_BODY)).code(),
                "声明 epub 实为 pdf=422");
        byte[] epub = BookZipFixtures.epubZip();
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "乙", "pdf", epub)).code(),
                "声明 pdf 实为 epub=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "丙", "cbz", epub)).code(),
                "声明 cbz 实为 epub（zip 族内条目形态不符）=422");
        byte[] corrupt = new byte[]{(byte) 'P', (byte) 'K', 3, 4, 7, 7, 7, 7};
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "丁", "cbz", corrupt)).code(),
                "坏 zip 声明 cbz=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "戊", "txt", PDF_BODY)).code(),
                "文本声明+二进制内容=422");
    }

    @Test
    @DisplayName("白名单正例过双判进入存储写入（非 ApiException 即校验通过）")
    void whitelistFormatsPassDoubleCheck() throws Exception {
        // 大小写归一：PDF 大写声明 + pdf 内容
        assertPassesValidation(() -> upload("u1", "a-pdf", "PDF", PDF_BODY));
        // CBZ：图片 zip
        byte[] cbz = BookZipFixtures.zip(Map.of("001.jpg", new byte[]{1, 2, 3, 4}));
        assertPassesValidation(() -> upload("u1", "a-cbz", "cbz", cbz));
        // EPUB：mimetype 条目 zip
        assertPassesValidation(() -> upload("u1", "a-epub", "epub", BookZipFixtures.epubZip()));
        // 文本族：宽容面
        assertPassesValidation(() -> upload("u1", "a-txt", "txt", "纯文本正文".getBytes(StandardCharsets.UTF_8)));
        assertPassesValidation(() -> upload("u1", "a-html", "html",
                "<!DOCTYPE html><html></html>".getBytes(StandardCharsets.UTF_8)));
        assertPassesValidation(() -> upload("u1", "a-md", "md", "# 标题".getBytes(StandardCharsets.UTF_8)));
    }

    @Test
    @DisplayName("顺序纪律：dedup 409 先于双判（本人同名同大小即使内容不符仍 409）")
    void dedupPrecedesSniff() throws Exception {
        byte[] body = "重复内容".getBytes(StandardCharsets.UTF_8);
        insert("u1", "重复书", "pdf", body.length);
        ApiException conflict = assertThrows(ApiException.class, () -> upload("u1", "重复书", "pdf", body));
        assertEquals(ErrorCode.CONFLICT, conflict.code(), "dedup 在存储写入前拦截，先于双判");
    }

    @Test
    @DisplayName("空体 400（既有语义回归）")
    void emptyBodyRejected() {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> upload("u1", "书", "pdf", new byte[0])).code());
    }

    // ---------- 工具 ----------

    /** 正例收口：抛出的必须是存储层 RuntimeException（无 S3），而不是 4xx 校验 ApiException。 */
    private void assertPassesValidation(ThrowingRunnable runnable) {
        Exception failure = assertThrows(Exception.class, runnable::run);
        assertFalse(failure instanceof ApiException,
                "过双判后不得再抛校验类 ApiException，实抛: " + failure);
        assertTrue(failure instanceof RuntimeException, "存储层失败应为 RuntimeException: " + failure);
    }

    private void upload(String userId, String title, String format, byte[] body) throws Exception {
        BookTestRouter.Route route = router.route("POST", "/api/books/upload");
        assertNotNull(route);
        String query = "title=" + java.net.URLEncoder.encode(title, StandardCharsets.UTF_8)
                + "&format=" + format;
        BinaryExchange exchange = new BinaryExchange(query, body);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        throw new IllegalStateException("handler 未抛异常（响应=" + exchange.captured.status + "）");
    }

    private void uploadNoFormat(String userId, String title, byte[] body) throws Exception {
        BookTestRouter.Route route = router.route("POST", "/api/books/upload");
        assertNotNull(route);
        BinaryExchange exchange = new BinaryExchange("title=" + title, body);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        throw new IllegalStateException("handler 未抛异常");
    }

    private void insert(String userId, String title, String format, long size) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor(null);
        b.setFormat(format);
        b.setObjectKey("books/" + userId + "/" + UUID.randomUUID() + "." + format);
        b.setFileSize(size);
        b.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(b);
    }

    @FunctionalInterface
    private interface ThrowingRunnable {
        void run() throws Exception;
    }

    /** 二进制请求体交换夹具（BOO-11 嗅探测试需真实 zip 字节；String 往返会破坏二进制）。 */
    private static final class BinaryExchange implements HttpExchange {

        private final HttpRequest request;
        private final CapturingResponse captured = new CapturingResponse();
        private final Map<String, Object> attrs = new LinkedHashMap<>();

        BinaryExchange(String query, byte[] body) {
            Map<String, String> headers = new LinkedHashMap<>();
            headers.put("Content-Type", "application/octet-stream");
            this.request = new HttpRequest("POST", "/api/books/upload", query, headers, Map.of(), body);
        }

        @Override
        public HttpRequest request() {
            return request;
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
            return "book-upload-format-test";
        }

        @Override
        public HttpExchange withPathVars(Map<String, String> pathVars) {
            throw new UnsupportedOperationException("upload 无路径变量");
        }

        static final class CapturingResponse implements HttpResponse {

            int status;
            Object body;

            @Override
            public void json(int status, Object body) {
                this.status = status;
                this.body = body;
            }

            @Override
            public void raw(int status, String contentType, byte[] body) {
                this.status = status;
                this.body = body;
            }

            @Override
            public void noContent() {
                this.status = 204;
            }
        }
    }
}
