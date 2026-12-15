package com.bb_docs.hermitix.book.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * BOO-11 CBZ（zip 漫画）页面清单解析：只枚举条目、不解压字节（zip-slip 免疫——清单仅回名称/序号，
 * 渲染字节由客户端经 /content 或 presign 直链取整本后 JSZip 自理，与 EPUB epub.js 同路径）。
 *
 * <p>页面=图片条目（jpg/jpeg/png/gif/webp/bmp，大小写不敏感），按 zip 内条目序编号（index 0 起）；
 * 非图片条目（缩略图/说明文件）跳过。坏 zip → 422 VALIDATION。
 */
public final class BookCbzReader {

    /** 一页：序号（清单内稳定键）+ 条目名（信息展示用）+ 字节数（-1=未知）。 */
    public record Page(int index, String name, long size) {
    }

    private static final Set<String> IMAGE_EXTS = Set.of("jpg", "jpeg", "png", "gif", "webp", "bmp");

    private BookCbzReader() {
    }

    /** 解析 CBZ 字节为页面清单；非法 zip 容器抛 422。 */
    public static List<Page> pages(byte[] zipBytes) {
        if (zipBytes == null || zipBytes.length == 0) {
            throw new ApiException(ErrorCode.VALIDATION, "CBZ 解析失败：空文件");
        }
        if (!BookFormats.hasZipEocd(zipBytes)) {
            throw new ApiException(ErrorCode.VALIDATION, "CBZ 解析失败：非法 zip（缺中央目录结束记录）");
        }
        List<Page> pages = new ArrayList<>();
        try (ZipInputStream zis = new ZipInputStream(new ByteArrayInputStream(zipBytes))) {
            ZipEntry entry;
            int index = 0;
            while ((entry = zis.getNextEntry()) != null) {
                if (!entry.isDirectory() && isImage(entry.getName())) {
                    long size = entry.getSize();
                    pages.add(new Page(index++, entry.getName(), size));
                }
                zis.closeEntry();
            }
        } catch (IOException | RuntimeException corrupt) {
            throw new ApiException(ErrorCode.VALIDATION, "CBZ 解析失败（非法 zip 容器）: " + corrupt.getMessage());
        }
        return pages;
    }

    private static boolean isImage(String entryName) {
        if (entryName == null) {
            return false;
        }
        int dot = entryName.lastIndexOf('.');
        if (dot < 0 || dot == entryName.length() - 1) {
            return false;
        }
        return IMAGE_EXTS.contains(entryName.substring(dot + 1).toLowerCase(Locale.ROOT));
    }
}
