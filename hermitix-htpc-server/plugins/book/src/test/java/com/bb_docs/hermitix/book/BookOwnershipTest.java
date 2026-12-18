package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookCategoryMapper;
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
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * SEC-04/SEC-06：书籍属主隔离（真实 H2 + 端点 handler）。
 * 书架/详情/阅读/进度读写一律按 Principal.userId 限定；非属主=不可见=404（book 契约表无 403）；
 * 上传 dedup 候选只取本人书架（消除他人同名同大小书误报 409）。
 */
class BookOwnershipTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private String pdfId;
    /** 第292轮：purge 缝记录（deleteBook 必须把书籍对象键交给 purge）。 */
    private final List<String> purgedKeys = new ArrayList<>();

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        pdfId = insert("u1", "三体", "刘慈欣", "pdf", 1024L);
        insert("u2", "沙丘", "弗兰克·赫伯特", "epub", 2048L);
        router = new BookTestRouter();
        // 真实 BookStorage：presign 本地签名照常（read 属主路径可测）；bucket 探测失败仅告警。
        // upload 的 put 无 S3 可写时抛 IllegalStateException（非 CONFLICT），
        // 恰好把 SEC-06 的断言收敛到「dedup 是否误报 409」这一语义上
        BookEndpoints.register(router, new BookEndpoints.Ctx(
                data, BookConfig.empty(), new BookStorage(BookConfig.empty()), new BookTestAuthService(), null,
                purgedKeys::add));
    }

    @Test
    @DisplayName("SEC-04：书架/详情/阅读按本人书架限定，u2 看不到 u1 的书")
    void shelfAndReadIsolated() throws Exception {
        // u1：只看到自己的三体
        assertEquals(1, shelfItems("u1", null), "u1 书架");
        assertEquals(1, shelfItems("u1", "三体"), "u1 检索自己书名");
        // u2：只看到自己的沙丘，检索 u1 书名不命中
        assertEquals(1, shelfItems("u2", null), "u2 书架");
        assertEquals(0, shelfItems("u2", "三体"), "u2 检索 u1 书名=空");

        ApiException detail = assertThrows(ApiException.class, () -> invoke("GET", "/api/books/{id}",
                Map.of("id", pdfId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, detail.code(), "u2 读 u1 书详情=404");

        ApiException read = assertThrows(ApiException.class, () -> invoke("GET", "/api/books/{id}/read",
                Map.of("id", pdfId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, read.code(), "u2 不得对 u1 的书取得阅读直链");

        // 属主路径不受影响
        assertEquals(200, statusOf("GET", "/api/books/{id}", Map.of("id", pdfId), null, null, "u1"), "u1 读自己书详情");
        PresignProbe probe = readOwn("u1");
        assertEquals(200, probe.status);
        assertEquals(pdfId, probe.bookId);
        assertNotNull(probe.url);
    }

    @Test
    @DisplayName("SEC-04：进度 GET/PUT 先验证书本归属，不得对他人/任意 bookId 写进度")
    void progressRequiresBookOwnership() throws Exception {
        ApiException save = assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/progress",
                Map.of("id", pdfId), null, "{\"position\":\"p1\",\"percent\":10}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, save.code(), "u2 不得对 u1 的书写进度");
        assertNull(data.mapper(ProgressMapper.class).find("u2", pdfId), "不得为不可见书落进度行");

        ApiException load = assertThrows(ApiException.class, () -> invoke("GET", "/api/books/{id}/progress",
                Map.of("id", pdfId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, load.code(), "u2 读 u1 书进度=404");

        // 属主读写不受影响
        assertEquals(200, statusOf("PUT", "/api/books/{id}/progress", Map.of("id", pdfId), null,
                "{\"position\":\"p9\",\"percent\":88}", "u1"), "u1 写自己书进度");
        ReadingProgress p = data.mapper(ProgressMapper.class).find("u1", pdfId);
        assertNotNull(p);
        assertEquals(88, p.getPercent());
        assertEquals(200, statusOf("GET", "/api/books/{id}/progress", Map.of("id", pdfId), null, null, "u1"),
                "u1 读自己书进度");
    }

    @Test
    @DisplayName("SEC-06：上传 dedup 只比本人书架，他人同名同大小不得 409；本人重复仍 409")
    void uploadDedupScopedToOwner() throws Exception {
        // 他人同名同大小（u2 的沙丘 epub 2048B）：修复前 dedup 全局命中→CONFLICT（红）；
        // 修复后 dedup 通过、进入 degraded put 抛 IllegalStateException（非 CONFLICT，绿）。
        // 上传成功落库（put→insert）依赖真实 S3，不属 SEC-06 语义面，不入本测试。
        Exception foreignDup = assertThrows(Exception.class,
                () -> uploadRaw("u1", "沙丘", "弗兰克·赫伯特", "epub", 2048));
        assertFalse(foreignDup instanceof ApiException && ((ApiException) foreignDup).code() == ErrorCode.CONFLICT,
                "跨用户同名同大小不得 409（dedup 只比本人书架）");

        // 本人重复（setUp 直插的 u1 三体 pdf 1024B）→ 仍 409（dedup 在存储写入前拦截）
        ApiException ownDup = assertThrows(ApiException.class,
                () -> uploadRaw("u1", "三体", "刘慈欣", "pdf", 1024));
        assertEquals(ErrorCode.CONFLICT, ownDup.code());
    }

    // ---------- 工具 ----------

    private BookTestExchange invoke(String method, String path, Map<String, String> pathVars,
                                    String query, String body, String userId) throws Exception {
        BookTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        BookTestExchange exchange = new BookTestExchange(method, path, pathVars, query, body);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private int statusOf(String method, String path, Map<String, String> pathVars,
                         String query, String body, String userId) throws Exception {
        BookTestExchange e = invoke(method, path, pathVars, query, body, userId);
        return ((BookTestExchange.CapturedResponse) e.response()).status();
    }

    private int shelfItems(String userId, String q) throws Exception {
        BookTestExchange e = invoke("GET", "/api/books", Map.of(),
                q == null ? null : "q=" + java.net.URLEncoder.encode(q, java.nio.charset.StandardCharsets.UTF_8),
                null, userId);
        BookTestExchange.CapturedResponse r = (BookTestExchange.CapturedResponse) e.response();
        assertEquals(200, r.status());
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) r.body();
        return ((List<?>) body.get("items")).size();
    }

    private PresignProbe readOwn(String userId) throws Exception {
        BookTestExchange e = invoke("GET", "/api/books/{id}/read", Map.of("id", pdfId), null, null, userId);
        BookTestExchange.CapturedResponse r = (BookTestExchange.CapturedResponse) e.response();
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) r.body();
        return new PresignProbe(r.status(), (String) body.get("bookId"), (String) body.get("url"));
    }

    private void uploadRaw(String userId, String title, String author, String format, int size) throws Exception {
        String query = "title=" + java.net.URLEncoder.encode(title, java.nio.charset.StandardCharsets.UTF_8)
                + "&author=" + java.net.URLEncoder.encode(author, java.nio.charset.StandardCharsets.UTF_8)
                + "&format=" + format;
        invoke("POST", "/api/books/upload", Map.of(), query, "a".repeat(size), userId);
    }

    private String insert(String userId, String title, String author, String format, long size) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor(author);
        b.setFormat(format);
        b.setObjectKey("books/" + userId + "/" + UUID.randomUUID() + "." + format);
        b.setFileSize(size);
        b.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(b);
        return b.getId();
    }

    @Test
    @DisplayName("Q1：进度 percent 越界（150/-5）=400 校验拒绝；边界 0/100 正常保存")
    void progressPercentRangeValidated() throws Exception {
        // 反例：>100 与 <0 均被服务端拒绝（纵深防御：客户端 guard 之外的服务端兜底）
        ApiException over = assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/progress",
                Map.of("id", pdfId), null, "{\"position\":\"p1\",\"percent\":150}", "u1"));
        assertEquals(ErrorCode.VALIDATION, over.code(), "percent=150 必须 400");

        ApiException under = assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/progress",
                Map.of("id", pdfId), null, "{\"position\":\"p1\",\"percent\":-5}", "u1"));
        assertEquals(ErrorCode.VALIDATION, under.code(), "percent=-5 必须 400");

        // 反例落库不得发生
        assertNull(data.mapper(ProgressMapper.class).find("u1", pdfId), "越界请求不得落进度行");

        // 正例：边界 0 与 100 正常保存（读回一致）
        assertEquals(200, statusOf("PUT", "/api/books/{id}/progress",
                Map.of("id", pdfId), null, "{\"position\":\"p0\",\"percent\":0}", "u1"), "percent=0 合法");
        assertEquals(200, statusOf("PUT", "/api/books/{id}/progress",
                Map.of("id", pdfId), null, "{\"position\":\"p100\",\"percent\":100}", "u1"), "percent=100 合法");
        ReadingProgress p = data.mapper(ProgressMapper.class).find("u1", pdfId);
        assertNotNull(p, "边界用例应落进度行");
        assertEquals(100, p.getPercent(), "读回 percent=100");
    }

    private record PresignProbe(int status, String bookId, String url) {
    }
    // ---------- 第252轮：删除书籍（审核暴露的缺口） ----------

    @Test
    @DisplayName("第252轮：属主可删自己的书；删后书架不可见（200 {purged:true} + DB 无行；第292轮契约升级）")
    void ownerCanDeleteOwnBook() throws Exception {
        String objectKey = data.mapper(BookMapper.class).findById(pdfId).getObjectKey();
        BookTestExchange e = invoke("DELETE", "/api/books/{id}", Map.of("id", pdfId), null, null, "u1");
        BookTestExchange.CapturedResponse resp = (BookTestExchange.CapturedResponse) e.response();
        assertEquals(200, resp.status(), "第292轮契约：删除成功 200 {status/bookId/objectKey/purged}");
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertEquals("deleted", body.get("status"));
        assertEquals(Boolean.TRUE, body.get("purged"), "purge 成功披露");
        assertEquals(objectKey, body.get("objectKey"));
        assertTrue(purgedKeys.contains(objectKey), "书籍对象键必须交给 purge 缝");
        assertNull(data.mapper(BookMapper.class).findById(pdfId), "删除后 DB 必须查不到");
    }

    @Test
    @DisplayName("第252轮：不得删他人的书（SEC-04：404 且行仍在）")
    void cannotDeleteForeignBook() throws Exception {
        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("DELETE", "/api/books/{id}", Map.of("id", pdfId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "非属主=不可见=404");
        assertNotNull(data.mapper(BookMapper.class).findById(pdfId), "他人书籍不得被删");
    }

    @Test
    @DisplayName("第252轮：删书顺带解绑分类关联（不留孤儿链接）")
    void deleteBookUnlinksCategories() throws Exception {
        assertEquals(200, statusOf("DELETE", "/api/books/{id}", Map.of("id", pdfId), null, null, "u1"),
                "第292轮契约：删除成功 200");
        assertTrue(data.mapper(BookCategoryMapper.class).linksByBook(pdfId).isEmpty(),
                "删除后该书不得残留分类链接");
    }
}
