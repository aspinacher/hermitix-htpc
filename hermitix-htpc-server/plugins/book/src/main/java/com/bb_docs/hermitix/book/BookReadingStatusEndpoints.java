package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.BookStatusMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookFormats;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * BOO-24 阅读统计与想读清单端点（M5；T-BOO-04 planned「想读清单 3」服务端实现）。
 *
 * <p>契约：想读清单 3 条（GET/POST /api/books/wants + DELETE /api/books/wants/{bookId}）——
 * 想读=book.read_status='want'（状态列单一事实源，不另建表；客户端 book_wants 为本列投影镜像，
 * 见 03-数据模型-卷4D）。阅读状态 PUT /api/books/{id}/status（want|reading|finished 闭集，
 * games 域 B7 同族语义）。统计 GET /api/books/stats（册数/字节量/格式分布/状态分布/进度覆盖/
 * 书签笔记计数；阅读时长维度不做——book_progress 无时长数据源，已回报主会话裁决）。
 *
 * <p>路由顺序：/api/books/wants 与 /api/books/stats 为 3 段静态，与在役 /api/books/{id} 同段数——
 * 宿主 first-match-wins（RouterImpl.invokeRoute 注册序扫描）下必须先于 BookEndpoints 注册
 * （BookPlugin 顺序保证；机制先例 /api/transcode/profiles 先于 {taskId}；回归防护 BookShelfRouteOrderTest）。
 * 权限：BookGuard 鉴权 + findByIdVisible 属主可见（非属主=不可见=404，book 契约表无 403）。
 */
final class BookReadingStatusEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 阅读状态闭集（want/reading/finished；NULL=未标记不在写入面）。 */
    static final Set<String> STATUSES = Set.of("want", "reading", "finished");

    private BookReadingStatusEndpoints() {
    }

    static void register(Router router, BookEndpoints.Ctx c) {
        Middleware guard = BookGuard.guard(c.auth());
        router.get("/api/books/wants", guard, e -> listWants(e, c));
        router.post("/api/books/wants", guard, e -> addWant(e, c));
        router.delete("/api/books/wants/{bookId}", guard, e -> removeWant(e, c));
        router.get("/api/books/stats", guard, e -> stats(e, c));
        router.put("/api/books/{id}/status", guard, e -> updateStatus(e, c));
    }

    // ---------- 想读清单（planned 3） ----------

    /** 想读清单：read_status='want' 书实体（书架首页数据面）；{items,count,limit,offset}。 */
    private static void listWants(HttpExchange e, BookEndpoints.Ctx c) {
        String userId = BookGuard.userIdOf(e, c.auth());
        Map<String, String> q = e.request().queryParams();
        int limit = clamp(intOf(q.get("limit"), 50), 1, 500);
        int offset = Math.max(0, intOf(q.get("offset"), 0));
        BookStatusMapper mapper = c.data().mapper(BookStatusMapper.class);
        List<Book> items = mapper.listByStatus(userId, "want", limit, offset);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", items);
        out.put("count", mapper.countByStatus(userId, "want"));
        out.put("limit", limit);
        out.put("offset", offset);
        e.response().json(200, out);
    }

    /** 加入想读：{bookId} 必填；幂等——已是 want → 200 回同态；新标记 → 201。 */
    private static void addWant(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireBodyBookId(e);
        String userId = BookGuard.userIdOf(e, c.auth());
        Book book = c.data().mapper(BookMapper.class).findByIdVisible(bookId, userId);
        if (book == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + bookId);
        }
        BookStatusMapper mapper = c.data().mapper(BookStatusMapper.class);
        if ("want".equals(book.getReadStatus())) {
            e.response().json(200, Map.of("bookId", bookId, "status", "want"));
            return;
        }
        mapper.updateStatus(bookId, userId, "want");
        e.response().json(201, Map.of("bookId", bookId, "status", "want"));
    }

    /** 移出想读：非 want（含未标记）→ 404（删行语义对齐书签批）；成功 → 204。 */
    private static void removeWant(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = e.request().pathVar("bookId");
        requireNonBlank(bookId, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book book = requireVisibleById(e, c, userId, bookId);
        if (!"want".equals(book.getReadStatus())) {
            throw new ApiException(ErrorCode.NOT_FOUND, "不在想读清单: " + bookId);
        }
        c.data().mapper(BookStatusMapper.class).updateStatus(bookId, userId, null);
        e.response().noContent();
    }

    // ---------- 阅读状态 ----------

    /** 阅读状态：status 必填且属闭集（422）；回更新后的 Book 实体（readStatus 已刷新）。 */
    private static void updateStatus(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = e.request().pathVar("id");
        requireNonBlank(bookId, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        requireVisibleById(e, c, userId, bookId);
        JsonNode body = jsonBody(e);
        JsonNode statusNode = body.path("status");
        if (!statusNode.isTextual() || statusNode.asText().isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "status 必填（want|reading|finished）");
        }
        String status = statusNode.asText();
        if (!STATUSES.contains(status)) {
            throw new ApiException(ErrorCode.VALIDATION, "status 非法: " + status + "（闭集 want|reading|finished）");
        }
        c.data().mapper(BookStatusMapper.class).updateStatus(bookId, userId, status);
        Book updated = c.data().mapper(BookMapper.class).findByIdVisible(bookId, userId);
        e.response().json(200, updated);
    }

    // ---------- 统计 ----------

    /** 阅读统计（仅本人书架）：册数/字节量/格式分布/状态分布/进度覆盖/书签笔记计数（camelCase 键）。 */
    private static void stats(HttpExchange e, BookEndpoints.Ctx c) {
        String userId = BookGuard.userIdOf(e, c.auth());
        BookStatusMapper mapper = c.data().mapper(BookStatusMapper.class);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("totalBooks", mapper.countTotal(userId));
        out.put("totalFileSize", mapper.sumFileSize(userId));
        Map<String, Long> byFormat = new LinkedHashMap<>();
        for (String format : BookFormats.WHITELIST.stream().sorted().toList()) {
            byFormat.put(format, mapper.countByFormat(userId, format));
        }
        out.put("byFormat", byFormat);
        Map<String, Long> byReadStatus = new LinkedHashMap<>();
        for (String status : List.of("want", "reading", "finished")) {
            byReadStatus.put(status, mapper.countByStatus(userId, status));
        }
        byReadStatus.put("unmarked", mapper.countByStatus(userId, null));
        out.put("byReadStatus", byReadStatus);
        out.put("withProgress", mapper.countWithProgress(userId));
        out.put("bookmarks", mapper.countBookmarks(userId));
        out.put("notes", mapper.countNotes(userId));
        e.response().json(200, out);
    }

    // ---------- 工具 ----------

    /** path {id} + 属主可见校验（404 口径与在役端点一致）。 */
    private static Book requireVisibleById(HttpExchange e, BookEndpoints.Ctx c, String userId, String id) {
        Book book = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (book == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        return book;
    }

    /** body 取 {bookId}（POST /api/books/wants 无路径变量）。 */
    private static String requireBodyBookId(HttpExchange e) {
        JsonNode body = jsonBody(e);
        JsonNode node = body.path("bookId");
        if (!node.isTextual() || node.asText().isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "bookId 必填");
        }
        return node.asText().trim();
    }

    private static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空");
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }

    private static int intOf(String v, int def) {
        if (v == null || v.isBlank()) {
            return def;
        }
        try {
            return Integer.parseInt(v.trim());
        } catch (NumberFormatException nfe) {
            return def;
        }
    }

    private static int clamp(int v, int min, int max) {
        return Math.max(min, Math.min(max, v));
    }
}
