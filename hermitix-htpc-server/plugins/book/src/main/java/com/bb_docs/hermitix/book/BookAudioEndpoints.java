package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookAudioFormats;
import com.bb_docs.hermitix.book.service.BookAudioProbeService;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * BOO-21 有声书播放（服务端章节结构端点）：GET /api/books/{id}/chapters。
 *
 * <p>对齐 media 域 GET /api/media/{id}/chapters 先例（Q-P17c）：服务端 ffprobe 实时探测；
 * 探测失败 → 显式失败（禁假空列表 / 禁编造章节）；容器确无章节 → 空列表（正常态）。
 * book 域差异：
 * <ul>
 *   <li>Host 信封 + camelCase（book 契约表口径；media 的 snake_case 不适用）；</li>
 *   <li>仅有声书格式（mp3/m4a/m4b，BookAudioFormats 白名单）提供，其余 422
 *       （与 BookFormatEndpoints.pages 的 CBZ 门同口径）；</li>
 *   <li>探测失败错误码：book 的 ErrorCode 枚举无 503（server-api 不在本批写范围），
 *       取最接近的 EXTERNAL(502)——media 先例为 503 probe_failed 固定文案，细节只进日志。</li>
 * </ul>
 *
 * <p>播放位置进度不设独立端点：复用 GET/PUT /api/books/{id}/progress——position 不透明串
 * 承载时间轴秒数（T-BOO-01「position 不透明串 + percent 展示」口径；BOO-21=秒语义与
 * EPUB=CFI 共存，book 记录 format 列为歧义消解键），零 schema 变更（契约测试见
 * BookAudioProgressSemanticsTest）。播放字节通道复用 /read presign 与 /content 同源转发。
 *
 * <p>路由顺序：/api/books/{id}/chapters 为 4 段、尾段字面量 "chapters" 唯一——与
 * {id}/read|content|progress|bookmarks|notes|pages|categories 及 categories/tree 均不互相
 * 遮蔽（尾段字面量互异）；注册置于 BookPlugin.start 各路由族之后（宿主 first-match-wins，
 * RouterImpl.invokeRoute 注册序扫描；回归防护见 BookAudioRouteOrderTest）。
 */
final class BookAudioEndpoints {

    private static final Logger LOG = LoggerFactory.getLogger(BookAudioEndpoints.class);

    private BookAudioEndpoints() {
    }

    static void register(Router router, BookEndpoints.Ctx c) {
        register(router, c, new BookAudioProbeService(c.cfg(), c.storage()));
    }

    /** 测试缝：注入桩探测（BookAudioChaptersEndpointTest）。 */
    static void register(Router router, BookEndpoints.Ctx c, BookAudioProbeService probe) {
        Middleware guard = BookGuard.guard(c.auth());
        router.get("/api/books/{id}/chapters", guard, e -> chapters(e, c, probe));
    }

    private static void chapters(HttpExchange e, BookEndpoints.Ctx c, BookAudioProbeService probe) {
        String id = e.request().pathVar("id");
        requireNonBlank(id, "book id");
        String userId = BookGuard.userIdOf(e, c.auth());
        Book book = c.data().mapper(BookMapper.class).findByIdVisible(id, userId);
        if (book == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "书不存在: " + id);
        }
        String format = book.getFormat() == null ? "" : book.getFormat().toLowerCase(Locale.ROOT);
        if (!BookAudioFormats.isAudio(format)) {
            throw new ApiException(ErrorCode.VALIDATION, "仅有声书格式（mp3/m4a/m4b）提供章节清单: " + format);
        }
        BookAudioProbeService.ProbeResult result;
        try {
            result = probe.probe(book.getObjectKey());
        } catch (RuntimeException failure) {
            // sec-baseline-audit #4 同口径（media listChapters 先例）：异常消息含服务器路径与
            // 预签名 URL，直出即外泄；对外固定文案，细节只进服务端日志（traceId 可对查）。
            LOG.warn("有声书探测失败 book={} traceId={} detail={}", id, e.traceId(), failure.getMessage());
            throw new ApiException(ErrorCode.EXTERNAL, "有声书探测失败");
        }
        List<Map<String, Object>> chapters = new ArrayList<>();
        for (BookAudioProbeService.Chapter chapter : result.chapters()) {
            Map<String, Object> row = new LinkedHashMap<>();
            row.put("index", chapter.index());
            row.put("title", chapter.title());
            row.put("startSeconds", chapter.startSeconds());
            row.put("endSeconds", chapter.endSeconds());
            chapters.add(row);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("bookId", book.getId());
        out.put("format", format);
        out.put("durationSeconds", result.durationSeconds());
        out.put("chapters", chapters);
        e.response().json(200, out);
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }
}
