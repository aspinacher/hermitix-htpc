package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.service.BookAudioFormats;
import com.bb_docs.hermitix.book.service.BookFormats;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-21 音频准入面纯函数测试（白名单/双嗅探/内容类型/准入文本）。
 * 口径对齐 BookFormatsTest：无容器、纯断言；音频族与电子书族互不隶属。
 */
class BookAudioFormatsTest {

    @Test
    @DisplayName("白名单：mp3/m4a/m4b；大小写归一；白名单外 null（含电子书格式）")
    void whitelistNormalize() {
        assertEquals("mp3", BookAudioFormats.normalize("MP3"));
        assertEquals("m4a", BookAudioFormats.normalize(" m4a "));
        assertEquals("m4b", BookAudioFormats.normalize("M4B"));
        assertNull(BookAudioFormats.normalize("mobi"), "MOBI=Won' 不在音频侧");
        assertNull(BookAudioFormats.normalize("azw3"), "AZW3=Won' 不在音频侧");
        assertNull(BookAudioFormats.normalize("epub"), "电子书白名单不在音频侧（归 BookFormats）");
        assertNull(BookAudioFormats.normalize(null));
        assertTrue(BookAudioFormats.isAudio("mp3"));
        assertTrue(BookAudioFormats.isAudio("m4b"));
        assertFalse(BookAudioFormats.isAudio("pdf"));
        assertFalse(BookAudioFormats.isAudio(null));
    }

    @Test
    @DisplayName("嗅探：ID3/帧同步 → mp3 族；ftyp → mp4 族；pdf/文本/zip/短体 → unknown")
    void sniffFamilies() {
        assertEquals(BookAudioFormats.SNIFF_MP3, BookAudioFormats.sniff(id3Body()));
        assertEquals(BookAudioFormats.SNIFF_MP3, BookAudioFormats.sniff(frameSyncBody()));
        assertEquals(BookAudioFormats.SNIFF_MP4, BookAudioFormats.sniff(ftypBody("M4B ")));
        assertEquals(BookAudioFormats.SNIFF_MP4, BookAudioFormats.sniff(ftypBody("M4A ")));
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookAudioFormats.sniff(pdfBody()));
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookAudioFormats.sniff("纯文本".getBytes(StandardCharsets.UTF_8)));
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookAudioFormats.sniff(new byte[]{(byte) 'P', (byte) 'K', 3, 4, 7, 7, 7, 7, 7, 7, 7, 7}), "zip 头非音频族");
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookAudioFormats.sniff(new byte[]{1, 2, 3}), "短体 unknown");
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookAudioFormats.sniff(null));
    }

    @Test
    @DisplayName("双判：mp3 声明↔mp3 族；m4a/m4b 声明↔mp4 族；跨族与文本嗅探一律 false（音频无宽容面）")
    void consistentStrict() {
        assertTrue(BookAudioFormats.consistent("mp3", BookAudioFormats.SNIFF_MP3));
        assertTrue(BookAudioFormats.consistent("m4a", BookAudioFormats.SNIFF_MP4));
        assertTrue(BookAudioFormats.consistent("m4b", BookAudioFormats.SNIFF_MP4));
        assertFalse(BookAudioFormats.consistent("mp3", BookAudioFormats.SNIFF_MP4));
        assertFalse(BookAudioFormats.consistent("m4b", BookAudioFormats.SNIFF_MP3));
        assertFalse(BookAudioFormats.consistent("m4a", BookAudioFormats.SNIFF_MP3));
        assertFalse(BookAudioFormats.consistent("m4b", BookFormats.SNIFF_TEXT), "文本族嗅探不过音频准入");
        assertFalse(BookAudioFormats.consistent("mp3", BookFormats.SNIFF_UNKNOWN));
        assertFalse(BookAudioFormats.consistent("m4b", BookFormats.SNIFF_PDF));
    }

    @Test
    @DisplayName("内容类型：mp3→audio/mpeg；m4a/m4b→audio/mp4；白名单外 octet-stream")
    void contentTypes() {
        assertEquals("audio/mpeg", BookAudioFormats.contentTypeFor("mp3"));
        assertEquals("audio/mp4", BookAudioFormats.contentTypeFor("m4a"));
        assertEquals("audio/mp4", BookAudioFormats.contentTypeFor("m4b"));
        assertEquals("application/octet-stream", BookAudioFormats.contentTypeFor("epub"));
        assertEquals("application/octet-stream", BookAudioFormats.contentTypeFor(null));
    }

    @Test
    @DisplayName("准入文本：电子书六格式 + 音频三格式合并、稳定排序（上传 400 提示共用）")
    void acceptanceTextCoversBothWhitelists() {
        String text = BookAudioFormats.acceptanceText();
        for (String f : BookFormats.WHITELIST) {
            assertTrue(text.contains(f), "必须含电子书格式: " + f);
        }
        for (String f : BookAudioFormats.WHITELIST) {
            assertTrue(text.contains(f), "必须含音频格式: " + f);
        }
        assertEquals("cbz, epub, html, m4a, m4b, md, mp3, pdf, txt", text);
    }

    // ---------- 夹具 ----------

    private static byte[] id3Body() {
        byte[] body = new byte[16];
        body[0] = 'I'; body[1] = 'D'; body[2] = '3';
        return body;
    }

    private static byte[] frameSyncBody() {
        byte[] body = new byte[16];
        body[0] = (byte) 0xFF;
        body[1] = (byte) 0xFB; // 同步位全 1 + MPEG1 Layer3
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
}
