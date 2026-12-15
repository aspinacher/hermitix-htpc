package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookAudioProbeService;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-21 章节清单端点测试（真实 H2 + BookAudioEndpoints + 桩探测注入）。
 * 口径对齐 media chapters 先例（Q-P17c）：探测失败 → 显式失败（禁假空列表 / 禁编造章节）；
 * 容器无章节 → 空列表正常态；仅有声书格式提供（其余 422，pages 端点 CBZ 门同口径）；
 * 非属主=404（book 契约表无 403）。book 域差异：Host 信封 + camelCase；探测失败=EXTERNAL(502)
 * （book ErrorCode 枚举无 503，server-api 不在本批写范围，取最接近口径）。
 */
class BookAudioChaptersEndpointTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private StubProbe probe;
    private String mp3Id;
    private String epubId;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        mp3Id = insert("u1", "有声书样本", "mp3", "books/u1/sample.mp3", 2048L);
        epubId = insert("u1", "电子书样本", "epub", "books/u1/ebook.epub", 4096L);
        probe = new StubProbe();
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                BookStorage.degraded(BookConfig.empty()), new BookTestAuthService(), null);
        BookAudioEndpoints.register(router, ctx, probe);
    }

    @Test
    @DisplayName("属主取章节：bookId/format/durationSeconds/chapters（camelCase）+ 探测收到该书 objectKey")
    @SuppressWarnings("unchecked")
    void ownerGetsChapters() throws Exception {
        probe.canned = new BookAudioProbeService.ProbeResult(List.of(
                new BookAudioProbeService.Chapter(0, "第一章", 0.0, 360.0),
                new BookAudioProbeService.Chapter(1, "第二章", 360.0, 720.0)), 720);
        BookTestExchange.CapturedResponse resp = invoke("u1", mp3Id);
        assertEquals(200, resp.status());
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertEquals(mp3Id, body.get("bookId"));
        assertEquals("mp3", body.get("format"));
        assertEquals(720, body.get("durationSeconds"));
        List<Map<String, Object>> chapters = (List<Map<String, Object>>) body.get("chapters");
        assertEquals(2, chapters.size());
        assertEquals(0, chapters.get(0).get("index"));
        assertEquals("第一章", chapters.get(0).get("title"));
        assertEquals(0.0, ((Number) chapters.get(0).get("startSeconds")).doubleValue());
        assertEquals(360.0, ((Number) chapters.get(0).get("endSeconds")).doubleValue());
        assertEquals(1, chapters.get(1).get("index"));
        assertEquals("第二章", chapters.get(1).get("title"));
        assertEquals("books/u1/sample.mp3", probe.lastObjectKey, "探测输入=该书对象键");
    }

    @Test
    @DisplayName("容器无章节 → 200 空列表（正常态，非失败）")
    @SuppressWarnings("unchecked")
    void emptyChaptersNormal() throws Exception {
        probe.canned = new BookAudioProbeService.ProbeResult(List.of(), 100);
        BookTestExchange.CapturedResponse resp = invoke("u1", mp3Id);
        assertEquals(200, resp.status());
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertTrue(((List<Object>) body.get("chapters")).isEmpty(), "无章节=空列表");
        assertEquals(100, body.get("durationSeconds"));
    }

    @Test
    @DisplayName("探测失败 → EXTERNAL(502) 显式失败（禁假空列表 / 禁编造章节）")
    void probeFailureExplicit() {
        probe.failure = new IllegalStateException("ffprobe 不可用（配置 ffprobe）: fake-path");
        ApiException failure = assertThrows(ApiException.class, () -> invoke("u1", mp3Id));
        assertEquals(ErrorCode.EXTERNAL, failure.code(),
                "探测依赖失败=502（book ErrorCode 无 503，EXTERNAL 最接近；media 先例 503 probe_failed）");
        assertFalse(failure.getMessage().contains("fake-path"), "对外文案禁泄露服务器路径");
    }

    @Test
    @DisplayName("非属主=404（无 403）；书不存在=404")
    void ownershipIsolation() {
        probe.canned = new BookAudioProbeService.ProbeResult(List.of(), 1);
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("u2", mp3Id));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "u2 不得取 u1 有声书章节");
        assertNull(probe.lastObjectKey, "非属主不得触发探测");
        ApiException missing = assertThrows(ApiException.class, () -> invoke("u1", UUID.randomUUID().toString()));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());
    }

    @Test
    @DisplayName("非有声书格式 → 422（EPUB 书无 ffprobe 章节；pages 端点门同口径）；格式门先于探测")
    void nonAudioFormatRejected() {
        probe.canned = new BookAudioProbeService.ProbeResult(List.of(), 1);
        ApiException failure = assertThrows(ApiException.class, () -> invoke("u1", epubId));
        assertEquals(ErrorCode.VALIDATION, failure.code());
        assertNull(probe.lastObjectKey, "格式门先于探测（非有声书不得触发 ffprobe）");
    }

    @Test
    @DisplayName("缺 id → 400")
    void blankIdRejected() {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("u1", "  ")).code());
    }

    // ---------- 工具 ----------

    private BookTestExchange.CapturedResponse invoke(String userId, String bookId) throws Exception {
        BookTestRouter.Route route = router.route("GET", "/api/books/{id}/chapters");
        assertNotNull(route);
        BookTestExchange exchange = new BookTestExchange("GET", "/api/books/{id}/chapters",
                Map.of("id", bookId), null, null);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return (BookTestExchange.CapturedResponse) exchange.response();
    }

    private String insert(String userId, String title, String format, String objectKey, long size) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor(null);
        b.setFormat(format);
        b.setObjectKey(objectKey);
        b.setFileSize(size);
        b.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(b);
        return b.getId();
    }

    /** 桩探测：固定结果 + 记录 objectKey + 故障注入（probe() 非 final = 测试缝）。 */
    private static final class StubProbe extends BookAudioProbeService {

        private BookAudioProbeService.ProbeResult canned;
        private RuntimeException failure;
        private String lastObjectKey;

        StubProbe() {
            super(BookConfig.empty(), BookStorage.degraded(BookConfig.empty()));
        }

        @Override
        public BookAudioProbeService.ProbeResult probe(String objectKey) {
            this.lastObjectKey = objectKey;
            if (failure != null) {
                throw failure;
            }
            return canned;
        }
    }
}
