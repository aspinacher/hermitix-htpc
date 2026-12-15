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
 * BOO-21 有声书上传准入面端点测试（真实 H2 + BookEndpoints.upload handler）。
 * 音频白名单（mp3/m4a/m4b，BookAudioFormats）与电子书白名单（BookFormats 冻结六格式）互不隶属；
 * 音频族双判两侧严格（无文本族宽容面）。正例以「非 ApiException」断言收口——测试环境用降级存储，
 * put 必失败，但失败形态是存储层 RuntimeException 而非 4xx 校验错（与 BookUploadFormatTest 同口径）。
 * 顺序纪律回归：dedup 409 先于音频双判 422；Won'（mobi/azw3）与视频容器（mp4）仍拒收。
 */
class BookAudioUploadTest {

    private BookH2DataAccess data;
    private BookTestRouter router;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        router = new BookTestRouter();
        // 降级存储：put 立即抛 IllegalStateException（确定性、无网络依赖）——正例校验通过口径不变。
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                BookStorage.degraded(BookConfig.empty()), new BookTestAuthService(), null);
        BookEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("音频正例过双判进入存储写入：mp3(ID3)/m4b(ftyp)/m4a(ftyp)/大小写归一")
    void audioFormatsPassDoubleCheck() throws Exception {
        assertPassesValidation(() -> upload("u1", "有声书-a", "mp3", id3Body()));
        assertPassesValidation(() -> upload("u1", "有声书-b", "m4b", ftypBody("M4B ")));
        assertPassesValidation(() -> upload("u1", "有声书-c", "m4a", ftypBody("M4A ")));
        assertPassesValidation(() -> upload("u1", "有声书-d", "M4B", ftypBody("M4B ")), "大小写归一");
    }

    @Test
    @DisplayName("音频双判不符 422：声明 mp3 实为 ftyp / 声明 m4b 实为 ID3 / 音频声明实为 pdf / 音频声明实为文本")
    void audioSniffMismatchRejected() throws Exception {
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "甲", "mp3", ftypBody("M4B "))).code(),
                "声明 mp3 实为 mp4 族=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "乙", "m4b", id3Body())).code(),
                "声明 m4b 实为 mp3 族=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "丙", "m4a", pdfBody())).code(),
                "声明音频实为 pdf=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> upload("u1", "丁", "mp3",
                        "纯文本".getBytes(StandardCharsets.UTF_8))).code(),
                "音频准入无文本族宽容面=422");
    }

    @Test
    @DisplayName("Won' / 非音频白名单仍拒收：mobi/azw3/视频容器 mp4 → 400")
    void nonAudioRejectsStillHold() throws Exception {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> upload("u1", "x", "mobi", id3Body())).code(),
                "MOBI=Won' 必须 400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> upload("u1", "x", "azw3", ftypBody("M4B "))).code(),
                "AZW3=Won' 必须 400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> upload("u1", "x", "mp4", ftypBody("isom"))).code(),
                "视频容器不在有声书准入面=400（归 media 域）");
    }

    @Test
    @DisplayName("顺序纪律：dedup 409 先于音频双判（本人同名同大小即使内容族不符仍 409）")
    void dedupPrecedesAudioSniff() throws Exception {
        byte[] body = ftypBody("M4B ");
        insert("u1", "同名同大小", "pdf", body.length);
        ApiException conflict = assertThrows(ApiException.class,
                () -> upload("u1", "同名同大小", "m4b", body));
        assertEquals(ErrorCode.CONFLICT, conflict.code(),
                "dedup 在存储写入前拦截，先于双判（幂等语义优先，既有契约不破）");
    }

    @Test
    @DisplayName("空体 400（既有语义回归：音频声明同样适用）")
    void emptyBodyRejectedForAudio() {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> upload("u1", "有声书", "mp3", new byte[0])).code());
    }

    // ---------- 工具 ----------

    /** 正例收口：抛出的必须是存储层 RuntimeException（降级 put），而不是 4xx 校验 ApiException。 */
    private void assertPassesValidation(ThrowingRunnable runnable) {
        assertPassesValidation(runnable, null);
    }

    private void assertPassesValidation(ThrowingRunnable runnable, String note) {
        Exception failure = assertThrows(Exception.class, runnable::run);
        assertFalse(failure instanceof ApiException,
                "过双判后不得再抛校验类 ApiException" + (note == null ? "" : "（" + note + "）") + "，实抛: " + failure);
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

    private static byte[] id3Body() {
        byte[] body = new byte[16];
        body[0] = 'I'; body[1] = 'D'; body[2] = '3';
        return body;
    }

    private static byte[] ftypBody(String majorBrand) {
        byte[] body = new byte[24];
        body[4] = 'f'; body[5] = 't'; body[6] = 'y'; body[7] = 'p';
        byte[] brand = majorBrand.getBytes(StandardCharsets.US_ASCII);
        System.arraycopy(brand, 0, body, 8, Math.min(4, brand.length));
        return body;
    }

    private static byte[] pdfBody() {
        return "%PDF-1.7 fake pdf body".getBytes(StandardCharsets.ISO_8859_1);
    }

    @FunctionalInterface
    private interface ThrowingRunnable {
        void run() throws Exception;
    }

    /** 二进制请求体交换夹具（与 BookUploadFormatTest.BinaryExchange 同构）。 */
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
            return "book-audio-upload-test";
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
