package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.service.BookCbzReader;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-11 CBZ 页面清单解析单元测试（合成 zip 样本，无存储依赖）。
 * 页面=图片条目按 zip 条目序编号；非图片条目跳过；坏 zip → 422。
 */
class BookCbzReaderTest {

    @Test
    @DisplayName("页面清单：图片条目按序编号；非图片条目与目录跳过；size 回传")
    void pagesFromSyntheticCbz() throws Exception {
        Map<String, byte[]> entries = new LinkedHashMap<>();
        entries.put("001.jpg", new byte[100]);
        entries.put("notes.txt", "阅读说明".getBytes(StandardCharsets.UTF_8));
        entries.put("cover.png", new byte[250]);
        entries.put("images/", new byte[0]);
        entries.put("002.JPEG", new byte[7]);
        List<BookCbzReader.Page> pages = BookCbzReader.pages(BookZipFixtures.zip(entries));
        assertEquals(3, pages.size(), "仅图片条目入清单（txt 与目录跳过，扩展名大小写不敏感）");
        assertEquals(0, pages.get(0).index());
        assertEquals("001.jpg", pages.get(0).name());
        assertEquals(100, pages.get(0).size());
        assertEquals(1, pages.get(1).index());
        assertEquals("cover.png", pages.get(1).name());
        assertEquals(250, pages.get(1).size());
        assertEquals(2, pages.get(2).index());
        assertEquals("002.JPEG", pages.get(2).name());
        assertEquals(7, pages.get(2).size());
    }

    @Test
    @DisplayName("扩展名过滤：gif/webp/bmp 入列；无扩展名与非图片扩展跳过")
    void extensionFiltering() throws Exception {
        Map<String, byte[]> entries = new LinkedHashMap<>();
        entries.put("a.gif", new byte[1]);
        entries.put("b.webp", new byte[1]);
        entries.put("c.bmp", new byte[1]);
        entries.put("d.pdf", new byte[1]);
        entries.put("noext", new byte[1]);
        List<BookCbzReader.Page> pages = BookCbzReader.pages(BookZipFixtures.zip(entries));
        assertEquals(3, pages.size());
        assertEquals(List.of("a.gif", "b.webp", "c.bmp"), pages.stream().map(BookCbzReader.Page::name).toList());
    }

    @Test
    @DisplayName("空 zip → 空清单（不抛错）")
    void emptyZipYieldsEmptyPages() throws Exception {
        assertTrue(BookCbzReader.pages(BookZipFixtures.zip(Map.of())).isEmpty());
    }

    @Test
    @DisplayName("坏 zip → 422 VALIDATION；空字节 → 422")
    void corruptZipRejected() {
        byte[] corrupt = new byte[]{(byte) 'P', (byte) 'K', 3, 4, 1, 2, 3};
        ApiException bad = assertThrows(ApiException.class, () -> BookCbzReader.pages(corrupt));
        assertEquals(ErrorCode.VALIDATION, bad.code(), "坏 zip 应 422");
        ApiException empty = assertThrows(ApiException.class, () -> BookCbzReader.pages(new byte[0]));
        assertEquals(ErrorCode.VALIDATION, empty.code(), "空文件应 422");
    }
}
