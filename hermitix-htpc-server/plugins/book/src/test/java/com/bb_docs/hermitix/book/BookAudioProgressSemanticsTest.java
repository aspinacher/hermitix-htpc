package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.ProgressMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.model.ReadingProgress;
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
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * BOO-21 播放位置进度语义契约测试（**零 schema 变更裁决**的回归防护）。
 *
 * <p>book_progress.position 为不透明串（T-BOO-01「position 不透明串 + percent 展示」口径）——
 * EPUB=CFI 串、有声书=时间轴秒数串共存，book 记录 format 列为歧义消解键；percent 仍为 0~100 整数。
 * 本测试钉住有声书侧「秒数串往返 + upsert 单行 + 既有校验不破」语义；若未来 schema 变更（如加列）
 * 使本测试红，即契约已变、需重新裁决（裁决记录见 boo-audio 批回报）。
 */
class BookAudioProgressSemanticsTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private String m4bId;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        m4bId = insert("u1", "长篇有声书", "m4b", 8192L);
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                BookStorage.degraded(BookConfig.empty()), new BookTestAuthService(), null);
        BookEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("时间轴秒数不透明串往返：position=秒数串原样落库，percent=整数百分比")
    @SuppressWarnings("unchecked")
    void timelineSecondsRoundTrip() throws Exception {
        assertEquals(200, invoke("PUT", "/api/books/{id}/progress", Map.of("id", m4bId),
                """
                {"position":"3725.75","percent":42}
                """
                , "u1"));
        ReadingProgress p = data.mapper(ProgressMapper.class).find("u1", m4bId);
        assertNotNull(p);
        assertEquals("3725.75", p.getPosition(), "position 不透明串承载时间轴秒数（原样落库，禁服务端解析）");
        assertEquals(42, p.getPercent());
        // GET 读回一致（实体回包）
        Object body = invokeReturningBody("GET", "/api/books/{id}/progress", Map.of("id", m4bId), null, "u1");
        ReadingProgress got = (ReadingProgress) body;
        assertEquals("3725.75", got.getPosition());
        assertEquals(42, got.getPercent());
    }

    @Test
    @DisplayName("upsert 语义：同书二次保存覆盖，唯一键 (user,book) 单行")
    void upsertSingleRow() throws Exception {
        invoke("PUT", "/api/books/{id}/progress", Map.of("id", m4bId),
                """
                {"position":"100.0","percent":2}
                """
                , "u1");
        invoke("PUT", "/api/books/{id}/progress", Map.of("id", m4bId),
                """
                {"position":"2500.5","percent":28}
                """
                , "u1");
        ReadingProgress p = data.mapper(ProgressMapper.class).find("u1", m4bId);
        assertNotNull(p);
        assertEquals("2500.5", p.getPosition(), "二次保存覆盖（upsert）");
        assertEquals(28, p.getPercent());
    }

    @Test
    @DisplayName("既有校验不破：percent 越界 422；非属主读写 404；position 可缺省")
    void existingValidationHolds() throws Exception {
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/progress",
                        Map.of("id", m4bId), """
                {"position":"10.0","percent":101}
                """
                , "u1")).code(),
                "percent 越界仍 422（有声书侧不放松既有校验）");
        assertEquals(ErrorCode.NOT_FOUND,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/progress",
                        Map.of("id", m4bId), """
                {"position":"10.0","percent":10}
                """
                , "u2")).code(),
                "非属主写进度仍 404（SEC-04 口径）");
        // position 可缺省（percent-only 保存，既有语义）
        assertEquals(200, invoke("PUT", "/api/books/{id}/progress", Map.of("id", m4bId),
                """
                {"percent":50}
                """
                , "u1"));
        assertNull(data.mapper(ProgressMapper.class).find("u1", m4bId).getPosition(),
                "position 缺省 → null（既有语义）");
    }

    // ---------- 工具 ----------

    private int invoke(String method, String template, Map<String, String> pathVars, String bodyJson, String userId)
            throws Exception {
        BookTestRouter.Route route = router.route(method, template);
        assertNotNull(route);
        BookTestExchange exchange = new BookTestExchange(method, template, pathVars, null, bodyJson);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return ((BookTestExchange.CapturedResponse) exchange.response()).status();
    }

    private Object invokeReturningBody(String method, String template, Map<String, String> pathVars,
            String bodyJson, String userId) throws Exception {
        BookTestRouter.Route route = router.route(method, template);
        assertNotNull(route);
        BookTestExchange exchange = new BookTestExchange(method, template, pathVars, null, bodyJson);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return ((BookTestExchange.CapturedResponse) exchange.response()).body();
    }

    private String insert(String userId, String title, String format, long size) {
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
        return b.getId();
    }
}
