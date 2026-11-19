package com.bb_docs.hermitix.media.service;

import java.util.Locale;
import java.util.Set;

/**
 * 对象键（object key）工具：判断是否为视频、抽取标题。
 *
 * <p>扫描入库与人工登记共用同一套规则，纯函数实现便于单元测试。
 */
public final class MediaKey {

    /** 允许入库的视频后缀 */
    private static final Set<String> VIDEO_EXT = Set.of(
            "mp4", "m4v", "mkv", "avi", "mov", "wmv", "flv", "webm",
            "ts", "m2ts", "mpg", "mpeg", "rmvb", "rm", "vob", "iso");

    /** 库扫描与目录遍历时需要忽略的目录/文件名标记 */
    private static final Set<String> IGNORED_SEGMENTS = Set.of(
            "transcode", ".ds_store", "thumbs", "thumbnail", "temp", "tmp");

    private MediaKey() {
    }

    /** 取小写扩展名；无扩展名返回空串 */
    public static String extension(String key) {
        if (key == null) {
            return "";
        }
        String name = fileName(key);
        int dot = name.lastIndexOf('.');
        if (dot < 0 || dot == name.length() - 1) {
            return "";
        }
        return name.substring(dot + 1).toLowerCase(Locale.ROOT);
    }

    /** 取对象键中的文件名部分 */
    public static String fileName(String key) {
        if (key == null) {
            return "";
        }
        String k = key.replace('\\', '/');
        int slash = k.lastIndexOf('/');
        return slash < 0 ? k : k.substring(slash + 1);
    }

    /** 是否为可入库的视频对象 */
    public static boolean isVideo(String key) {
        if (key == null || key.isBlank() || key.endsWith("/")) {
            return false;
        }
        String lower = key.toLowerCase(Locale.ROOT);
        for (String seg : lower.split("/")) {
            if (IGNORED_SEGMENTS.contains(seg)) {
                return false;
            }
        }
        if (lower.startsWith("transcode/") || lower.contains("/transcode/")) {
            return false;
        }
        return VIDEO_EXT.contains(extension(key));
    }

    /** 去掉扩展名的文件名词干（入库时的原始标题） */
    public static String stem(String key) {
        String name = fileName(key);
        int dot = name.lastIndexOf('.');
        String base = dot > 0 ? name.substring(0, dot) : name;
        return base.isBlank() ? fileName(key) : base;
    }

    /**
     * 从原始文件名推测可读标题：去掉扩展名、发布组方括号、分辨率与编码噪点。
     */
    public static String titleFrom(String raw) {
        if (raw == null || raw.isBlank()) {
            return raw;
        }
        String t = stem(raw);
        // 年份只在被分隔符包围时才算噪点（"流浪地球.2019.1080p" 去掉 2019，片名《2012》保留）
        t = t.replaceAll("(?<=[._\\-\\s])(19|20)\\d{2}(?=[._\\-\\s])", " ");
        t = t.replaceAll("\\[[^]]*]", " ").replaceAll("\\([^)]*\\)", " ");
        t = t.replaceAll("(?i)\\b\\d{3,4}p\\b|\\bx26[45]\\b|\\bh26[45]\\b|\\bhevc\\b|\\baac\\b"
                + "|\\bbluray\\b|\\bwebrip\\b|\\bweb-dl\\b|\\bhdrip\\b|\\bdts\\b|\\b10bit\\b", " ");
        t = t.replaceAll("[._]+", " ").replaceAll("\\s{2,}", " ").trim();
        return t.isEmpty() ? raw : t;
    }
}
