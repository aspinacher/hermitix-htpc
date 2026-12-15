package com.bb_docs.hermitix.book.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;

import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.NodeList;
import javax.xml.parsers.DocumentBuilderFactory;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * BOO-02 元数据自提取（EPUB OPF，本地文件、零外网）：从书内 META-INF/container.xml 定位 OPF，
 * 抽取 dc:title/creator/publisher/date/description/identifier(ISBN) 作元数据建议值。
 *
 * <p>裁决口径：在线刮削源不接（需求侧 Q5 无白名单 → 占位；C6 LAN 边界禁外网依赖），本类是
 * 「本地元数据文件（OPF）」候选形态的服务端实现；建议值不自动落库，由调用方（PUT metadata）决定。
 * XML 解析全程禁 DTD/外部实体（XXE 防护）；缺 container/OPF/字段 → 对应项 null（best-effort，不抛错）；
 * 非法 zip 容器 → 422 VALIDATION。
 */
public final class BookEpubMetadata {

    /** 提取结果（缺失字段=null；publishedYear 从 dc:date 抽 4 位年份）。 */
    public record EpubMetadata(String title, String author, String publisher, Integer publishedYear,
                               String summary, String isbn) {
    }

    public static final EpubMetadata EMPTY = new EpubMetadata(null, null, null, null, null, null);

    private static final Pattern YEAR = Pattern.compile("(\\d{4})");
    private static final Pattern TAGS = Pattern.compile("<[^>]*>");
    private static final Pattern ISBN_DASHED = Pattern.compile("[0-9Xx-]{5,32}");

    private BookEpubMetadata() {
    }

    /** 从 EPUB 字节提取元数据；非法 zip 抛 422，其余缺项 best-effort 回 null。 */
    public static EpubMetadata extract(byte[] epubBytes) {
        if (epubBytes == null || epubBytes.length == 0) {
            throw new ApiException(ErrorCode.VALIDATION, "EPUB 解析失败：空文件");
        }
        if (!BookFormats.hasZipEocd(epubBytes)) {
            throw new ApiException(ErrorCode.VALIDATION, "EPUB 解析失败：非法 zip（缺中央目录结束记录）");
        }
        String opfPath;
        String opfXml;
        try (ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(epubBytes))) {
            String containerXml = null;
            ZipEntry entry;
            while ((entry = zis.getNextEntry()) != null) {
                if (!entry.isDirectory() && "META-INF/container.xml".equals(entry.getName())) {
                    containerXml = new String(zis.readAllBytes(), java.nio.charset.StandardCharsets.UTF_8);
                }
            }
            opfPath = containerXml == null ? null : findRootfile(containerXml);
            if (opfPath == null) {
                return EMPTY;
            }
            opfXml = null;
            // 重新遍历取 OPF（ZipInputStream 单遍限制；条目数有限，重开开销可接受）
        } catch (IOException | RuntimeException corrupt) {
            throw new ApiException(ErrorCode.VALIDATION, "EPUB 解析失败（非法 zip 容器）: " + corrupt.getMessage());
        }
        try (ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(epubBytes))) {
            ZipEntry entry;
            while ((entry = zis.getNextEntry()) != null) {
                if (opfPath.equals(entry.getName())) {
                    opfXml = new String(zis.readAllBytes(), java.nio.charset.StandardCharsets.UTF_8);
                    break;
                }
            }
        } catch (IOException | RuntimeException corrupt) {
            throw new ApiException(ErrorCode.VALIDATION, "EPUB 解析失败（OPF 读取）: " + corrupt.getMessage());
        }
        if (opfXml == null) {
            return EMPTY;
        }
        return parseOpf(opfXml);
    }

    /** container.xml → rootfile@full-path（取第一个）。 */
    private static String findRootfile(String containerXml) {
        Document doc = parseXml(containerXml);
        if (doc == null) {
            return null;
        }
        NodeList rootfiles = doc.getElementsByTagName("rootfile");
        for (int i = 0; i < rootfiles.getLength(); i++) {
            String path = rootfiles.item(i).getAttributes().getNamedItem("full-path") == null
                    ? null : rootfiles.item(i).getAttributes().getNamedItem("full-path").getNodeValue();
            if (path != null && !path.isBlank()) {
                return path.trim();
            }
        }
        return null;
    }

    /** OPF → dc 元数据（namespaceAware=false，按前缀限定名取元素）。 */
    static EpubMetadata parseOpf(String opfXml) {
        Document doc = parseXml(opfXml);
        if (doc == null) {
            return EMPTY;
        }
        String title = firstText(doc, "dc:title");
        String author = joinAll(doc, "dc:creator", "; ");
        String publisher = firstText(doc, "dc:publisher");
        Integer year = yearOf(firstText(doc, "dc:date"));
        String summary = stripTags(firstText(doc, "dc:description"));
        String isbn = isbnOf(doc);
        return new EpubMetadata(title, author, publisher, year, summary, isbn);
    }

    /** XXE 防护：禁 DTD 声明 + 禁外部实体 + 不展开实体引用；解析失败回 null（best-effort）。 */
    private static Document parseXml(String xml) {
        try {
            DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
            factory.setNamespaceAware(false);
            factory.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
            factory.setFeature("http://xml.org/sax/features/external-general-entities", false);
            factory.setFeature("http://xml.org/sax/features/external-parameter-entities", false);
            factory.setXIncludeAware(false);
            factory.setExpandEntityReferences(false);
            return factory.newDocumentBuilder().parse(new ByteArrayInputStream(xml.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
        } catch (Exception malformed) {
            return null;
        }
    }

    private static String firstText(Document doc, String tagName) {
        NodeList nodes = doc.getElementsByTagName(tagName);
        if (nodes.getLength() == 0) {
            return null;
        }
        String text = nodes.item(0).getTextContent();
        return text == null || text.isBlank() ? null : text.trim();
    }

    private static String joinAll(Document doc, String tagName, String separator) {
        NodeList nodes = doc.getElementsByTagName(tagName);
        List<String> parts = new ArrayList<>();
        for (int i = 0; i < nodes.getLength(); i++) {
            String text = nodes.item(i).getTextContent();
            if (text != null && !text.isBlank()) {
                parts.add(text.trim());
            }
        }
        return parts.isEmpty() ? null : String.join(separator, parts);
    }

    private static Integer yearOf(String dateText) {
        if (dateText == null) {
            return null;
        }
        Matcher matcher = YEAR.matcher(dateText);
        if (!matcher.find()) {
            return null;
        }
        try {
            int year = Integer.parseInt(matcher.group(1));
            return year >= 1 && year <= 2500 ? year : null;
        } catch (NumberFormatException ignored) {
            return null;
        }
    }

    private static String stripTags(String text) {
        if (text == null) {
            return null;
        }
        String stripped = TAGS.matcher(text).replaceAll(" ").replaceAll("\\s+", " ").trim();
        return stripped.isEmpty() ? null : stripped;
    }

    /** dc:identifier：scheme=ISBN 优先；否则取形态像 ISBN 的首个（去连字符 10/13 位）。 */
    private static String isbnOf(Document doc) {
        NodeList nodes = doc.getElementsByTagName("dc:identifier");
        String fallback = null;
        for (int i = 0; i < nodes.getLength(); i++) {
            Element element = (Element) nodes.item(i);
            String text = element.getTextContent() == null ? "" : element.getTextContent().trim();
            if (text.isEmpty()) {
                continue;
            }
            String scheme = element.getAttribute("scheme");
            if ("ISBN".equalsIgnoreCase(scheme)) {
                return normalizeIsbn(text);
            }
            if (fallback == null && ISBN_DASHED.matcher(text).matches() && normalizeIsbn(text) != null) {
                fallback = normalizeIsbn(text);
            }
        }
        return fallback;
    }

    /**
     * 去连字符/空格归一；ISBN-10=9 位数字+末位可 X，ISBN-13=13 位纯数字；其余形态 null。
     * （public：BookMetadataEndpoints 录入校验复用。）
     */
    public static String normalizeIsbn(String raw) {
        String compact = raw.replace("-", "").replace(" ", "").toUpperCase(java.util.Locale.ROOT);
        if (compact.length() == 10 && compact.matches("[0-9]{9}[0-9X]")) {
            return compact;
        }
        if (compact.length() == 13 && compact.matches("[0-9]{13}")) {
            return compact;
        }
        return null;
    }
}
