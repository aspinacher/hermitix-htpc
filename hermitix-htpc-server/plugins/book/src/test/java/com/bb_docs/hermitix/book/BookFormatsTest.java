package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.service.BookFormats;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-11 格式白名单/双判/内容类型单元测试（纯函数面）。
 * 白名单口径=需求文档卷R3b BOO-11（Must: EPUB2/3+CBZ；Could: PDF/TXT/HTML/MD；Won': MOBI/AZW3）。
 */
class BookFormatsTest {

    @Test
    @DisplayName("normalize：白名单六格式原样通过；大小写/空白归一；Won' 格式与非法值 null")
    void normalizeWhitelist() {
        for (String format : new String[]{"epub", "pdf", "cbz", "txt", "html", "md"}) {
            assertEquals(format, BookFormats.normalize(format), "白名单格式应原样通过: " + format);
        }
        assertEquals("epub", BookFormats.normalize("EPUB"), "大写归一");
        assertEquals("pdf", BookFormats.normalize(" PDF "), "空白归一");
        assertNull(BookFormats.normalize("mobi"), "MOBI=Won' 必须拒收");
        assertNull(BookFormats.normalize("azw3"), "AZW3=Won' 必须拒收");
        assertNull(BookFormats.normalize("djvu"));
        assertNull(BookFormats.normalize(null));
        assertNull(BookFormats.normalize("   "));
    }

    @Test
    @DisplayName("sniff：pdf magic / EPUB mimetype 条目 / CBZ 图片 zip / 空 zip / 坏 zip")
    void sniffBinaryFamilies() throws Exception {
        byte[] pdf = "%PDF-1.7\n%âãÏÓ".getBytes(StandardCharsets.ISO_8859_1);
        assertEquals(BookFormats.SNIFF_PDF, BookFormats.sniff(pdf), "%PDF magic 应判 pdf");

        assertEquals(BookFormats.SNIFF_EPUB, BookFormats.sniff(BookZipFixtures.epubZip()),
                "首条目 mimetype=application/epub+zip 应判 epub");

        byte[] cbz = BookZipFixtures.zip(java.util.Map.of("001.jpg", new byte[]{1, 2, 3}));
        assertEquals(BookFormats.SNIFF_CBZ, BookFormats.sniff(cbz), "图片 zip 无 mimetype 条目应判 cbz");

        assertEquals(BookFormats.SNIFF_CBZ, BookFormats.sniff(BookZipFixtures.zip(java.util.Map.of())),
                "空 zip 归档归 zip 族（cbz）");

        byte[] corrupt = new byte[]{(byte) 'P', (byte) 'K', 3, 4, 9, 9, 9, 9};
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookFormats.sniff(corrupt), "坏 zip 应拒认（unknown）");
    }

    @Test
    @DisplayName("sniff：html 头 / 纯文本 / 过短与 null")
    void sniffTextFamilies() {
        assertEquals(BookFormats.SNIFF_HTML, BookFormats.sniff("<!DOCTYPE html>\n<html>".getBytes(StandardCharsets.UTF_8)));
        assertEquals(BookFormats.SNIFF_HTML, BookFormats.sniff("  <html><body>x</body></html>".getBytes(StandardCharsets.UTF_8)));
        assertEquals(BookFormats.SNIFF_TEXT, BookFormats.sniff("三体：地球文明向宇宙发出第一声啼鸣。".getBytes(StandardCharsets.UTF_8)));
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookFormats.sniff(new byte[]{1, 2}), "过短→unknown");
        assertEquals(BookFormats.SNIFF_UNKNOWN, BookFormats.sniff(null));
    }

    @Test
    @DisplayName("consistent 双判矩阵：二进制族严格对应；文本族宽容")
    void consistentMatrix() {
        assertTrue(BookFormats.consistent("pdf", BookFormats.SNIFF_PDF));
        assertTrue(BookFormats.consistent("epub", BookFormats.SNIFF_EPUB));
        assertTrue(BookFormats.consistent("cbz", BookFormats.SNIFF_CBZ));
        assertTrue(BookFormats.consistent("txt", BookFormats.SNIFF_TEXT));
        assertTrue(BookFormats.consistent("html", BookFormats.SNIFF_HTML));
        assertTrue(BookFormats.consistent("md", BookFormats.SNIFF_UNKNOWN), "md 声明+不可辨内容应宽容");
        assertTrue(BookFormats.consistent("txt", BookFormats.SNIFF_HTML), "文本族内互判宽容");
        assertFalse(BookFormats.consistent("epub", BookFormats.SNIFF_PDF), "声明 epub 实为 pdf=不符");
        assertFalse(BookFormats.consistent("pdf", BookFormats.SNIFF_CBZ));
        assertFalse(BookFormats.consistent("txt", BookFormats.SNIFF_PDF), "文本声明+二进制内容=不符");
        assertFalse(BookFormats.consistent("cbz", BookFormats.SNIFF_EPUB), "cbz 与 epub 同 zip 族但条目形态不同=不符");
        assertFalse(BookFormats.consistent("html", BookFormats.SNIFF_EPUB));
        assertFalse(BookFormats.consistent("epub", BookFormats.SNIFF_UNKNOWN), "声明二进制而内容不可辨=不符");
    }

    @Test
    @DisplayName("contentTypeFor：六格式映射 + 白名单外兜底 octet-stream")
    void contentTypeMapping() {
        assertEquals("application/pdf", BookFormats.contentTypeFor("pdf"));
        assertEquals("application/epub+zip", BookFormats.contentTypeFor("epub"));
        assertEquals("application/vnd.comicbook+zip", BookFormats.contentTypeFor("cbz"));
        assertEquals("text/plain; charset=UTF-8", BookFormats.contentTypeFor("txt"));
        assertEquals("text/html; charset=UTF-8", BookFormats.contentTypeFor("html"));
        assertEquals("text/markdown; charset=UTF-8", BookFormats.contentTypeFor("md"));
        assertEquals("application/octet-stream", BookFormats.contentTypeFor(null));
        assertEquals("application/octet-stream", BookFormats.contentTypeFor("mobi"), "白名单外兜底");
    }
}
