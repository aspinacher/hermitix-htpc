package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookCbzReader;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * BOO-11 CBZ 页面清单端点（M5）：GET /api/books/{id}/pages → {bookId,format,pageCount,pages[{index,name,size}]}。
 *
 * <p>服务端形态裁决：只出清单不出逐页字节——逐页端点每请求都要整本回源 S3（N 页=N×整本出口流量），
 * 渲染字节由客户端经在役 /content 或 presign 直链取整本后 JSZip 自理（web-console 已随 epub.js 携带
 * JSZip，与 EPUB 渲染同路径）；清单价值=页数（CBZ 进度 percent 分母）与条目序。非 CBZ → 422；
 * 权限/404 口径与在役端点一致（BookGuard + findByIdVisible，非属主=404）。
 */
final class BookFormatEndpoints {

    private BookFormatEndpoints() {
    }

    static void register(Router router, BookEndpoints.Ctx c) {
        Middleware guard = BookGuard.guard(c.auth());
        router.get("/api/books/{id}/pages", guard, e -> pages(e, c));
    }

    private static void pages(HttpExchange e, BookEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book book = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (book == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        String format = book.getFormat() == null ? "" : book.getFormat().toLowerCase(Locale.ROOT);
        if (!"cbz".equals(format)) {
            throw new ApiException(ErrorCode.VALIDATION, "仅 CBZ 书籍提供页面清单: " + format);
        }
        byte[] bytes;
        try {
            bytes = c.storage().get(book.getObjectKey());
        } catch (RuntimeException failure) {
            throw new ApiException(ErrorCode.INTERNAL, "书本内容读取失败: " + failure.getMessage());
        }
        List<BookCbzReader.Page> pages = BookCbzReader.pages(bytes);
        List<Map<String, Object>> pageItems = new ArrayList<>();
        for (BookCbzReader.Page page : pages) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("index", page.index());
            item.put("name", page.name());
            item.put("size", page.size());
            pageItems.add(item);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("bookId", book.getId());
        out.put("format", format);
        out.put("pageCount", pages.size());
        out.put("pages", pageItems);
        e.response().json(200, out);
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }
}
