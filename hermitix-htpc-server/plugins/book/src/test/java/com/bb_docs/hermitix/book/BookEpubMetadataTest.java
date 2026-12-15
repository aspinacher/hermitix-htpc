package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.service.BookEpubMetadata;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * BOO-02 EPUB OPF 元数据自提取单元测试（合成 EPUB，无存储依赖；零外网）。
 * 覆盖：全字段提取 / 缺项 best-effort / 无 container / 非法 zip / XXE 拒绝 / 多 creator / ISBN 归一。
 */
class BookEpubMetadataTest {

    private static final String CONTAINER = """
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:container\">
  <rootfiles>
    <rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>
  </rootfiles>
</container>""";

    private static byte[] epubWithOpf(String opf) throws Exception {
        Map<String, byte[]> entries = new LinkedHashMap<>();
        entries.put("mimetype", "application/epub+zip".getBytes(StandardCharsets.US_ASCII));
        entries.put("META-INF/container.xml", CONTAINER.getBytes(StandardCharsets.UTF_8));
        entries.put("OEBPS/content.opf", opf.getBytes(StandardCharsets.UTF_8));
        return BookZipFixtures.zip(entries);
    }

    @Test
    @DisplayName("全字段提取：title/creator/publisher/date 年份/description 去标签/identifier ISBN 归一")
    void extractFullMetadata() throws Exception {
        String opf = """
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<package version=\"3.0\" xmlns=\"http://www.idpf.org/2007/opf\">
  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">
    <dc:title>三体</dc:title>
    <dc:creator>刘慈欣</dc:creator>
    <dc:publisher>重庆出版社</dc:publisher>
    <dc:date>2008-01-01</dc:date>
    <dc:description>&lt;p&gt;地球文明向宇宙发出第一声啼鸣。&lt;/p&gt;</dc:description>
    <dc:identifier scheme=\"ISBN\">978-7-5366-9293-0</dc:identifier>
  </metadata>
</package>""";
        BookEpubMetadata.EpubMetadata meta = BookEpubMetadata.extract(epubWithOpf(opf));
        assertEquals("三体", meta.title());
        assertEquals("刘慈欣", meta.author());
        assertEquals("重庆出版社", meta.publisher());
        assertEquals(2008, meta.publishedYear(), "dc:date 应抽 4 位年份");
        assertEquals("地球文明向宇宙发出第一声啼鸣。", meta.summary(), "description 应去 HTML 标签");
        assertEquals("9787536692930", meta.isbn(), "ISBN 应去连字符归一");
    }

    @Test
    @DisplayName("缺项 best-effort：仅 title 时其余 null；date 无年份 → year null")
    void extractBestEffortOnMissingFields() throws Exception {
        String opf = """
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<package xmlns=\"http://www.idpf.org/2007/opf\">
  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">
    <dc:title>沙丘</dc:title>
    <dc:date>未知</dc:date>
  </metadata>
</package>""";
        BookEpubMetadata.EpubMetadata meta = BookEpubMetadata.extract(epubWithOpf(opf));
        assertEquals("沙丘", meta.title());
        assertNull(meta.author());
        assertNull(meta.publisher());
        assertNull(meta.publishedYear(), "date 无 4 位年份 → null");
        assertNull(meta.summary());
        assertNull(meta.isbn());
    }

    @Test
    @DisplayName("多 creator 以分号连接；identifier 无 scheme 但形态像 ISBN 也提取")
    void multipleCreatorsAndBareIsbn() throws Exception {
        String opf = """
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<package xmlns=\"http://www.idpf.org/2007/opf\">
  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">
    <dc:creator>甲</dc:creator>
    <dc:creator>乙</dc:creator>
    <dc:identifier>9787536692930</dc:identifier>
  </metadata>
</package>""";
        BookEpubMetadata.EpubMetadata meta = BookEpubMetadata.extract(epubWithOpf(opf));
        assertEquals("甲; 乙", meta.author());
        assertEquals("9787536692930", meta.isbn());
    }

    @Test
    @DisplayName("无 container.xml → EMPTY；非法 zip → 422")
    void missingContainerAndCorruptZip() throws Exception {
        Map<String, byte[]> entries = new LinkedHashMap<>();
        entries.put("mimetype", "application/epub+zip".getBytes(StandardCharsets.US_ASCII));
        entries.put("OEBPS/content.opf", "<package/>".getBytes(StandardCharsets.UTF_8));
        BookEpubMetadata.EpubMetadata meta = BookEpubMetadata.extract(BookZipFixtures.zip(entries));
        assertEquals(BookEpubMetadata.EMPTY, meta, "无 container 应回 EMPTY（best-effort 不抛错）");

        ApiException bad = assertThrows(ApiException.class, () -> BookEpubMetadata.extract(new byte[]{1, 2, 3, 4}));
        assertEquals(ErrorCode.VALIDATION, bad.code(), "非法 zip 应 422");
        ApiException empty = assertThrows(ApiException.class, () -> BookEpubMetadata.extract(new byte[0]));
        assertEquals(ErrorCode.VALIDATION, empty.code());
    }

    @Test
    @DisplayName("XXE 防护：含 DTD 的 OPF 拒绝解析（回 EMPTY，不展开外部实体）")
    void xxePayloadRejected() throws Exception {
        String opf = """
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE package [ <!ENTITY xxe SYSTEM \"file:///etc/passwd\"> ]>
<package xmlns=\"http://www.idpf.org/2007/opf\">
  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">
    <dc:title>&xxe;</dc:title>
  </metadata>
</package>""";
        BookEpubMetadata.EpubMetadata meta = BookEpubMetadata.extract(epubWithOpf(opf));
        assertEquals(BookEpubMetadata.EMPTY, meta, "DTD/外部实体必须被拒（禁 DTD 声明）");
    }

    @Test
    @DisplayName("normalizeIsbn：连字符/空格归一；10/13 位校验；非法形态 null")
    void normalizeIsbnUnit() {
        assertEquals("9787536692930", BookEpubMetadata.normalizeIsbn("978-7-5366-9293-0"));
        assertEquals("9787536692930", BookEpubMetadata.normalizeIsbn(" 978 7 5366 9293 0 "));
        assertEquals("0306406152", BookEpubMetadata.normalizeIsbn("0306406152"));
        assertEquals("030640615X", BookEpubMetadata.normalizeIsbn("030640615X"), "ISBN-10 校验位 X 合法");
        assertNull(BookEpubMetadata.normalizeIsbn("123"), "过短非法");
        assertNull(BookEpubMetadata.normalizeIsbn("978753669293"), "12 位非法");
        assertNull(BookEpubMetadata.normalizeIsbn("XXXXXXXXXX"), "多 X 非法");
        assertNull(BookEpubMetadata.normalizeIsbn("978753669293X"), "13 位含 X 非法");
    }
}
