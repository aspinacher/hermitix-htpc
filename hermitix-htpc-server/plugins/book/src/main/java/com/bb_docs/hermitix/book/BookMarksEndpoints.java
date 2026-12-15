package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookBookmarkMapper;
import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.BookNoteMapper;
import com.bb_docs.hermitix.book.model.BookBookmark;
import com.bb_docs.hermitix.book.model.BookNote;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.UUID;

/**
 * BOO-04 书签/笔记端点（T-BOO-04 planned 端点族服务端实现，M5）。
 *
 * <p>契约：书签 3 条（POST/GET/DELETE，无 PUT——书签=位置标记，改 label 走删后重加）；
 * 笔记 4 条（GET/POST/PUT/DELETE，对齐 planned annotations 族）。路由形态取嵌套
 * /api/books/{id}/bookmarks|notes（与在役 /api/books/{id}/progress 同构）：段数与
 * /api/books/{id}（3 段）不同，宿主 first-match-wins（RouterImpl.invokeRoute 按注册序）下
 * 互不遮蔽；扁平 /api/books/bookmarks 形态会被 {id} 吞掉并迫使 BookEndpoints 重排注册序，故弃用
 * （机制先例见 MediaPlayerRouteOrderTest；回归防护见 BookMarksRouteOrderTest）。
 *
 * <p>position=不透明串（EPUB=CFI、PDF=页码；BOO-G03 无语义标定→原样存取，T-BOO-01 口径）。
 * 权限：BookGuard 鉴权（无凭据 401）+ 书可见性 findByIdVisible（非属主=不可见=404，
 * book 契约表无 403）+ 行级 user+book 作用域。书签幂等：同 user×book×position 唯一
 * （uk_book_bookmark_pos），重复添加回已有行（200）；笔记同位置可多条。
 * 上限：position 500 / label 255 / 笔记 text 10240 字符（需求未定→自定口径，已回报主会话）。
 */
final class BookMarksEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** position 列宽（与 book_progress.position VARCHAR(500) 同口径）。 */
    static final int POSITION_MAX = 500;
    /** 书签 label 列宽。 */
    static final int LABEL_MAX = 255;
    /** 笔记 text 上限（10KiB 口径；列宽同值）。 */
    static final int NOTE_TEXT_MAX = 10240;

    private BookMarksEndpoints() {
    }

    static void register(Router router, BookEndpoints.Ctx c) {
        Middleware guard = BookGuard.guard(c.auth());
        // 书签（planned 3：POST/GET/DELETE）
        router.get("/api/books/{id}/bookmarks", guard, e -> listBookmarks(e, c));
        router.post("/api/books/{id}/bookmarks", guard, e -> addBookmark(e, c));
        router.delete("/api/books/{id}/bookmarks/{markId}", guard, e -> removeBookmark(e, c));
        // 笔记（planned annotations 4：GET/POST/PUT/DELETE）
        router.get("/api/books/{id}/notes", guard, e -> listNotes(e, c));
        router.post("/api/books/{id}/notes", guard, e -> addNote(e, c));
        router.put("/api/books/{id}/notes/{noteId}", guard, e -> updateNote(e, c));
        router.delete("/api/books/{id}/notes/{noteId}", guard, e -> removeNote(e, c));
    }

    // ---------- 书签 ----------

    /** 书签列表：仅属主书可见；返回数组（created_at 升序）。 */
    private static void listBookmarks(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireVisibleBook(e, c);
        String userId = BookGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(BookBookmarkMapper.class).listByBook(userId, bookId));
    }

    /** 添加书签：幂等——同 user×book×position 已存在→回已有行（200）；新→201 实体。 */
    private static void addBookmark(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireVisibleBook(e, c);
        String userId = BookGuard.userIdOf(e, c.auth());
        JsonNode body = jsonBody(e);
        String position = body.path("position").asText(null);
        if (position == null || position.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "position 必填（CFI/页码不透明串）");
        }
        requireMaxLength(position, POSITION_MAX, "position");
        String label = body.path("label").isTextual() ? body.path("label").asText() : null;
        if (label != null) {
            requireMaxLength(label, LABEL_MAX, "label");
        }
        BookBookmarkMapper mapper = c.data().mapper(BookBookmarkMapper.class);
        BookBookmark existing = mapper.findByPosition(userId, bookId, position);
        if (existing != null) {
            e.response().json(200, existing);
            return;
        }
        BookBookmark bookmark = new BookBookmark();
        bookmark.setId(UUID.randomUUID().toString());
        bookmark.setUserId(userId);
        bookmark.setBookId(bookId);
        bookmark.setPosition(position);
        bookmark.setLabel(label);
        bookmark.setCreatedAt(LocalDateTime.now());
        try {
            mapper.insert(bookmark);
        } catch (RuntimeException duplicate) {
            // 并发重复由唯一索引拦截 → 复读回已有行（幂等收口；非唯一冲突原样上抛）
            BookBookmark raced = mapper.findByPosition(userId, bookId, position);
            if (raced != null) {
                e.response().json(200, raced);
                return;
            }
            throw duplicate;
        }
        e.response().json(201, bookmark);
    }

    /** 删除书签：行不存在/非本人/非本书一律 404（book 契约无 403 口径）。 */
    private static void removeBookmark(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireVisibleBook(e, c);
        String userId = BookGuard.userIdOf(e, c.auth());
        String markId = e.request().pathVar("markId");
        requireNonBlank(markId, "mark id");
        int rows = c.data().mapper(BookBookmarkMapper.class).delete(markId, userId, bookId);
        if (rows == 0) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书签不存在: " + markId);
        }
        e.response().noContent();
    }

    // ---------- 笔记 ----------

    /** 笔记列表：仅属主书可见；返回数组（created_at 升序）。 */
    private static void listNotes(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireVisibleBook(e, c);
        String userId = BookGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(BookNoteMapper.class).listByBook(userId, bookId));
    }

    /** 添加笔记：position+text 必填；text 上限 10240 字符；同位置可多条。 */
    private static void addNote(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireVisibleBook(e, c);
        String userId = BookGuard.userIdOf(e, c.auth());
        JsonNode body = jsonBody(e);
        String position = requiredText(body, "position", "position 必填（CFI/页码不透明串）");
        requireMaxLength(position, POSITION_MAX, "position");
        String text = requiredText(body, "text", "text 必填（笔记正文）");
        requireNoteText(text);
        BookNote note = new BookNote();
        note.setId(UUID.randomUUID().toString());
        note.setUserId(userId);
        note.setBookId(bookId);
        note.setPosition(position);
        note.setText(text);
        note.setCreatedAt(LocalDateTime.now());
        c.data().mapper(BookNoteMapper.class).insert(note);
        e.response().json(201, note);
    }

    /** 更新笔记：text/position 至少其一；先读改写，回读实体（updated_at 已刷新）。 */
    private static void updateNote(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireVisibleBook(e, c);
        String userId = BookGuard.userIdOf(e, c.auth());
        String noteId = e.request().pathVar("noteId");
        requireNonBlank(noteId, "note id");
        BookNoteMapper mapper = c.data().mapper(BookNoteMapper.class);
        BookNote current = mapper.find(noteId, userId, bookId);
        if (current == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "笔记不存在: " + noteId);
        }
        JsonNode body = jsonBody(e);
        boolean hasText = body.path("text").isTextual();
        boolean hasPosition = body.path("position").isTextual();
        if (!hasText && !hasPosition) {
            throw new ApiException(ErrorCode.VALIDATION, "text/position 至少提供其一");
        }
        String position = current.getPosition();
        String text = current.getText();
        if (hasPosition) {
            position = body.path("position").asText();
            if (position.isBlank()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "position 不能为空");
            }
            requireMaxLength(position, POSITION_MAX, "position");
        }
        if (hasText) {
            text = body.path("text").asText();
            if (text.isBlank()) {
                throw new ApiException(ErrorCode.BAD_REQUEST, "text 不能为空");
            }
            requireNoteText(text);
        }
        mapper.update(noteId, userId, bookId, position, text);
        e.response().json(200, mapper.find(noteId, userId, bookId));
    }

    /** 删除笔记：行不存在/非本人/非本书一律 404。 */
    private static void removeNote(HttpExchange e, BookEndpoints.Ctx c) {
        String bookId = requireVisibleBook(e, c);
        String userId = BookGuard.userIdOf(e, c.auth());
        String noteId = e.request().pathVar("noteId");
        requireNonBlank(noteId, "note id");
        int rows = c.data().mapper(BookNoteMapper.class).delete(noteId, userId, bookId);
        if (rows == 0) {
            throw new ApiException(ErrorCode.NOT_FOUND, "笔记不存在: " + noteId);
        }
        e.response().noContent();
    }

    // ---------- 工具 ----------

    /** path 书 id + 属主可见校验（非属主/不存在=404，与 progress 端点同口径）。 */
    private static String requireVisibleBook(HttpExchange e, BookEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        if (c.data().mapper(BookMapper.class).findByIdVisible(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        return id;
    }

    private static void requireNoteText(String text) {
        if (text.length() > NOTE_TEXT_MAX) {
            throw new ApiException(ErrorCode.VALIDATION,
                    "text 过长（最大 " + NOTE_TEXT_MAX + " 字符，列宽）");
        }
    }

    private static void requireMaxLength(String value, int max, String field) {
        if (value.length() > max) {
            throw new ApiException(ErrorCode.VALIDATION, field + " 过长（最大 " + max + " 字符，列宽）");
        }
    }

    private static String requiredText(JsonNode body, String field, String message) {
        JsonNode node = body.path(field);
        if (!node.isTextual() || node.asText().isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, message);
        }
        return node.asText();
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
}
