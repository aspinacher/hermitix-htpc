package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.BookStatusMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookEpubMetadata;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.Locale;

/**
 * BOO-02 元数据端点（契约基线化·数据面半，M5）。
 *
 * <p>契约：PUT /api/books/{id}/metadata（手动录入/增强：isbn/publisher/publishedYear/summary 四列，
 * 部分更新=未提供字段不动、显式 JSON null=清除）；GET /api/books/{id}/metadata/extract（EPUB OPF
 * 本地自提取建议值，零外网——在线刮削源不接：Q5 无白名单→占位、C6 LAN 边界禁外网依赖，已裁决回报）。
 * 建议值不自动落库（避免静默改写用户数据），由客户端/用户决定后走 PUT 提交。
 * 权限：BookGuard + findByIdVisible（非属主=404，book 契约表无 403）。
 */
final class BookMetadataEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    private static final int ISBN_MAX = 32;
    private static final int PUBLISHER_MAX = 255;
    private static final int SUMMARY_MAX = 2048;
    private static final int YEAR_MIN = 1;
    private static final int YEAR_MAX = 2200;

    private BookMetadataEndpoints() {
    }

    static void register(Router router, BookEndpoints.Ctx c) {
        Middleware guard = BookGuard.guard(c.auth());
        router.put("/api/books/{id}/metadata", guard, e -> updateMetadata(e, c));
        router.get("/api/books/{id}/metadata/extract", guard, e -> extractMetadata(e, c));
    }

    // ---------- 手动录入/增强 ----------

    private static void updateMetadata(HttpExchange e, BookEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book book = requireVisibleBook(e, c, userId, id);
        JsonNode body = jsonBody(e);
        boolean hasIsbn = body.has("isbn");
        boolean hasPublisher = body.has("publisher");
        boolean hasYear = body.has("publishedYear");
        boolean hasSummary = body.has("summary");
        if (!hasIsbn && !hasPublisher && !hasYear && !hasSummary) {
            throw new ApiException(ErrorCode.VALIDATION, "isbn/publisher/publishedYear/summary 至少提供其一");
        }
        // 读改写：未提供=原值；显式 null=清除；值校验后整组更新
        String isbn = hasIsbn ? isbnOf(body.get("isbn")) : book.getIsbn();
        String publisher = hasPublisher ? publisherOf(body.get("publisher")) : book.getPublisher();
        Integer year = hasYear ? yearOf(body.get("publishedYear")) : book.getPublishedYear();
        String summary = hasSummary ? summaryOf(body.get("summary")) : book.getSummary();
        c.data().mapper(BookStatusMapper.class).updateMetadata(id, userId, isbn, publisher, year, summary);
        e.response().json(200, c.data().mapper(BookMapper.class).findByIdVisible(id, userId));
    }

    /** ISBN：显式 null=清除；文本去连字符/空格后 10/13 位 [0-9X]；其余形态 422。 */
    private static String isbnOf(JsonNode node) {
        if (node.isNull()) {
            return null;
        }
        if (!node.isTextual() || node.asText().isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "isbn 需为文本（清除请传 null）");
        }
        String raw = node.asText().trim();
        if (raw.length() > ISBN_MAX) {
            throw new ApiException(ErrorCode.VALIDATION, "isbn 过长（最大 " + ISBN_MAX + " 字符）");
        }
        String normalized = BookEpubMetadata.normalizeIsbn(raw);
        if (normalized == null) {
            throw new ApiException(ErrorCode.VALIDATION, "isbn 非法（需 10/13 位数字，末位可 X，可带连字符）");
        }
        return normalized;
    }

    private static String publisherOf(JsonNode node) {
        if (node.isNull()) {
            return null;
        }
        if (!node.isTextual() || node.asText().isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "publisher 需为非空文本（清除请传 null）");
        }
        String value = node.asText().trim();
        if (value.length() > PUBLISHER_MAX) {
            throw new ApiException(ErrorCode.VALIDATION, "publisher 过长（最大 " + PUBLISHER_MAX + " 字符，列宽）");
        }
        return value;
    }

    private static Integer yearOf(JsonNode node) {
        if (node.isNull()) {
            return null;
        }
        if (!node.isNumber()) {
            throw new ApiException(ErrorCode.VALIDATION, "publishedYear 需为整数（清除请传 null）");
        }
        int year = node.asInt();
        if (year < YEAR_MIN || year > YEAR_MAX) {
            throw new ApiException(ErrorCode.VALIDATION, "publishedYear 超出范围（" + YEAR_MIN + ".." + YEAR_MAX + "）: " + year);
        }
        return year;
    }

    private static String summaryOf(JsonNode node) {
        if (node.isNull()) {
            return null;
        }
        if (!node.isTextual() || node.asText().isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "summary 需为非空文本（清除请传 null）");
        }
        String value = node.asText();
        if (value.length() > SUMMARY_MAX) {
            throw new ApiException(ErrorCode.VALIDATION, "summary 过长（最大 " + SUMMARY_MAX + " 字符，列宽）");
        }
        return value;
    }

    // ---------- EPUB OPF 本地自提取 ----------

    /** 仅 EPUB；建议值回包（不自动落库）。非 EPUB → 422；存储失败 → 500（与 /content 同口径）。 */
    private static void extractMetadata(HttpExchange e, BookEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book book = requireVisibleBook(e, c, userId, id);
        String format = book.getFormat() == null ? "" : book.getFormat().toLowerCase(Locale.ROOT);
        if (!"epub".equals(format)) {
            throw new ApiException(ErrorCode.VALIDATION, "仅 EPUB 支持元数据自提取: " + format);
        }
        byte[] bytes;
        try {
            bytes = c.storage().get(book.getObjectKey());
        } catch (RuntimeException failure) {
            throw new ApiException(ErrorCode.INTERNAL, "书本内容读取失败: " + failure.getMessage());
        }
        e.response().json(200, BookEpubMetadata.extract(bytes));
    }

    // ---------- 工具 ----------

    private static Book requireVisibleBook(HttpExchange e, BookEndpoints.Ctx c, String userId, String id) {
        Book book = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (book == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        return book;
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
