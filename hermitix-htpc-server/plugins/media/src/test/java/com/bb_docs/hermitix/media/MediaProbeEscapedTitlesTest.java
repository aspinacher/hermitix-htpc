package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaProbeService;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * Round 279 · BE-01: chapter titles containing JSON escapes must decode correctly under Jackson.
 *
 * <p>These fixtures are exactly the cases the deleted hand-rolled regex + two-step unescape
 * (which only handled quote- and backslash-escapes) got wrong: unicode u-escapes, newline
 * escapes and the u-escaped backslash passed through literally. Jackson decodes every escape.
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding);
 * JSON escape sequences are assembled from a BS constant so no source-level unicode-escape
 * pre-processing ambiguity can occur.
 */
class MediaProbeEscapedTitlesTest {

    private static final String BS = "\\";

    private static String chapterJson(String titleToken) {
        return "{\"chapters\":[{\"id\":0,\"title\":" + titleToken
                + ",\"start_time\":\"0.000000\",\"end_time\":\"1.000000\"}],"
                + "\"format\":{\"duration\":\"1.000000\"}}";
    }

    private static String firstTitle(String json) {
        MediaProbeService.ProbeResult result = MediaProbeService.parseProbeJson(json);
        assertEquals(1, result.chapters().size());
        return result.chapters().get(0).title();
    }

    @Test
    void embeddedQuotesDecode() {
        String token = "\"" + "Say " + BS + "\"" + "Hi" + BS + "\"" + " today" + "\"";
        assertEquals("Say \"Hi\" today", firstTitle(chapterJson(token)));
    }

    @Test
    void backslashPathDecodes() {
        String token = "\"" + "C:" + BS + BS + "path" + BS + BS + "file" + "\"";
        assertEquals("C:" + BS + "path" + BS + "file", firstTitle(chapterJson(token)));
    }

    @Test
    void unicodeEscapesDecode() {
        // old parser passed the unicode u-escape sequences through literally; Jackson decodes them
        String token = "\"" + BS + "u4e2d" + BS + "u6587" + BS + "u6807" + BS + "u9898" + "\"";
        assertEquals("\u4e2d\u6587\u6807\u9898", firstTitle(chapterJson(token)));
    }

    @Test
    void newlineEscapeDecodes() {
        String token = "\"" + "line1" + BS + "nline2" + "\"";
        assertEquals("line1\nline2", firstTitle(chapterJson(token)));
    }

    @Test
    void mixedQuoteBackslashDecodes() {
        String token = "\"" + "a " + BS + "\"" + "b" + BS + BS + " c" + "\"";
        assertEquals("a \"b\\ c", firstTitle(chapterJson(token)));
    }

    @Test
    void unicodeBackslashDecodes() {
        // the u-escaped backslash (u005C): old parser kept the literal sequence, Jackson decodes it
        String token = "\"" + BS + "u005Cquote" + "\"";
        assertEquals(BS + "quote", firstTitle(chapterJson(token)));
    }

    @Test
    void missingChapterFieldsStayMissing() {
        // fault tolerance kept: keys absent -> missing (null), never fabricated (original comment semantics)
        String json = "{\"chapters\":[{\"id\":7}],\"format\":{\"duration\":\"1.0\"}}";
        MediaProbeService.ProbeResult result = MediaProbeService.parseProbeJson(json);
        assertEquals(1, result.chapters().size());
        MediaProbeService.MediaChapter chapter = result.chapters().get(0);
        assertEquals(7, chapter.index());
        assertNull(chapter.title());
        assertNull(chapter.startSeconds());
        assertNull(chapter.endSeconds());
    }
}