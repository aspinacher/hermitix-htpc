package com.bb_docs.hermitix.book.service;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * BOO-11 多格式支持：上传格式白名单 + 扩展名/magic 双判 + 内容类型映射。
 *
 * <p>白名单口径=需求文档卷R3b BOO-11（Must: EPUB2/3+CBZ；Could: PDF/TXT/HTML/MD；Won': MOBI/AZW3）：
 * 服务端白名单收 epub/pdf/cbz/txt/html/md 六项（MOBI/AZW3 等 Won' 格式一律拒收）。
 * 双判规则（扩展名声明 + 字节内容嗅探）：二进制格式（pdf/epub/cbz）声明与内容族不一致 → 422；
 * 文本族（txt/html/md）magic 无法互辨 → 宽容放行（与 EPUB 阅读器客户端 JSZip 渲染路径配套）。
 */
public final class BookFormats {

    /** 上传白名单（需求文档卷R3b BOO-11；Won' 格式不在列即拒收）。 */
    public static final Set<String> WHITELIST = Set.of("epub", "pdf", "cbz", "txt", "html", "md");

    /** 错误提示用的白名单文本（稳定排序）。 */
    public static final String WHITELIST_TEXT = "cbz, epub, html, md, pdf, txt";

    /** 文本族（magic 无法互辨，双判宽容面）。 */
    public static final Set<String> TEXT_FORMATS = Set.of("txt", "html", "md");

    /** 嗅探结果常量。 */
    public static final String SNIFF_PDF = "pdf";
    public static final String SNIFF_EPUB = "epub";
    public static final String SNIFF_CBZ = "cbz";
    public static final String SNIFF_HTML = "html";
    public static final String SNIFF_TEXT = "text";
    public static final String SNIFF_UNKNOWN = "unknown";

    private BookFormats() {
    }

    /** 扩展名归一（trim+小写）；白名单外返回 null（调用方 400）。 */
    public static String normalize(String v) {
        if (v == null) {
            return null;
        }
        String s = v.trim().toLowerCase(Locale.ROOT);
        return WHITELIST.contains(s) ? s : null;
    }

    /** 字节内容嗅探：pdf magic / zip 族（mimetype 条目区分 epub 与 cbz）/ html 头 / 其余归文本。 */
    public static String sniff(byte[] body) {
        if (body == null || body.length < 4) {
            return SNIFF_UNKNOWN;
        }
        if (body[0] == '%' && body[1] == 'P' && body[2] == 'D' && body[3] == 'F') {
            return SNIFF_PDF;
        }
        boolean zip = (body[0] == 'P' && body[1] == 'K' && body[2] == 3 && body[3] == 4)
                || (body[0] == 'P' && body[1] == 'K' && body[2] == 5 && body[3] == 6);
        if (zip) {
            return sniffZip(body);
        }
        String head = new String(body, 0, Math.min(body.length, 512), StandardCharsets.UTF_8).stripLeading();
        if (head.regionMatches(true, 0, "<!doctype html", 0, 14) || head.regionMatches(true, 0, "<html", 0, 5)) {
            return SNIFF_HTML;
        }
        return SNIFF_TEXT;
    }

    /**
     * zip 中央目录结束记录（EOCD，PK\x05\x06）探测：从尾部回扫（EOCD 22B + 注释最大 65535B 窗口）。
     * 真 zip 必有 EOCD——以此识别坏 zip/截断文件（ZipInputStream 对垃圾字节宽容，不能单独作判据）。
     */
    public static boolean hasZipEocd(byte[] body) {
        if (body == null || body.length < 22) {
            return false;
        }
        int start = Math.max(0, body.length - 22 - 65535);
        for (int i = body.length - 22; i >= start; i--) {
            if (body[i] == 'P' && body[i + 1] == 'K' && body[i + 2] == 5 && body[i + 3] == 6) {
                return true;
            }
        }
        return false;
    }

    /** zip 族细分：首条目为 mimetype 且内容以 application/epub+zip 开头 → epub；否则 cbz。 */
    private static String sniffZip(byte[] body) {
        if (!hasZipEocd(body)) {
            return SNIFF_UNKNOWN; // PK 头但无 EOCD：坏 zip/截断，拒认
        }
        try (ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(body))) {
            ZipEntry first = zis.getNextEntry();
            if (first == null) {
                return SNIFF_CBZ; // 空 zip 归档（仅中央目录记录）归 zip 族
            }
            if ("mimetype".equals(first.getName())) {
                byte[] buf = new byte[32];
                int read = zis.read(buf, 0, buf.length);
                String head = new String(buf, 0, Math.max(0, read), StandardCharsets.US_ASCII);
                if (head.startsWith("application/epub+zip")) {
                    return SNIFF_EPUB;
                }
            }
            return SNIFF_CBZ;
        } catch (IOException | RuntimeException corrupt) {
            return SNIFF_UNKNOWN; // 坏 zip：二进制族拒认，仅文本族声明可过双判
        }
    }

    /**
     * 双判一致性：声明格式 vs 嗅探结果。二进制族严格对应；文本族（html/text/unknown 嗅探）宽容——
     * txt/html/md magic 无法互辨，声明属文本族即放行。
     */
    public static boolean consistent(String format, String sniffed) {
        return switch (sniffed) {
            case SNIFF_PDF -> "pdf".equals(format);
            case SNIFF_EPUB -> "epub".equals(format);
            case SNIFF_CBZ -> "cbz".equals(format);
            default -> TEXT_FORMATS.contains(format);
        };
    }

    /** 存储/内容端点的内容类型（白名单外兜底 octet-stream）。 */
    public static String contentTypeFor(String format) {
        if (format == null) {
            return "application/octet-stream";
        }
        return switch (format) {
            case "pdf" -> "application/pdf";
            case "epub" -> "application/epub+zip";
            case "cbz" -> "application/vnd.comicbook+zip";
            case "txt" -> "text/plain; charset=UTF-8";
            case "html" -> "text/html; charset=UTF-8";
            case "md" -> "text/markdown; charset=UTF-8";
            default -> "application/octet-stream";
        };
    }
}
