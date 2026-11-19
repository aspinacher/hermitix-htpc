package com.bb_docs.hermitix.media.service;

import java.util.Locale;
import java.util.Set;

/**
 * 对象键（object key）工具：判断是否为视频、抽取标题。
 *
 * <p>扫描入库与人工登记共用同一套规则，纯函数实现便于单元测试。
 * 字符判定一律用码点/常量表达（源码内不出现反斜杠转义，与工程铁律一致）。
 */
public final class MediaKey {

    /** 允许入库的视频后缀 */
    private static final Set<String> VIDEO_EXT = Set.of(
            "mp4", "m4v", "mkv", "avi", "mov", "wmv", "flv", "webm",
            "ts", "m2ts", "mpg", "mpeg", "rmvb", "rm", "vob", "iso");

    /** 库扫描与目录遍历时需要忽略的目录/文件名标记 */
    private static final Set<String> IGNORED_SEGMENTS = Set.of(
            "transcode", ".ds_store", "thumbs", "thumbnail", "temp", "tmp");

    /** 词元分隔符（对应旧正则字符类 [._- ] 与空白） */
    private static final String SEPARATORS = "._- ";

    /** 发布噪点词（小写比较） */
    private static final Set<String> NOISE_WORDS = Set.of(
            "x264", "x265", "h264", "h265", "hevc", "aac", "bluray", "webrip",
            "web-dl", "hdrip", "dts", "10bit", "remux", "amzn", "webdl");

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

    /** 取对象键中的文件名部分（反斜杠码位 92 视作目录分隔兼容 Windows 输入） */
    public static String fileName(String key) {
        if (key == null) {
            return "";
        }
        char backslash = (char) 92;
        String k = key.indexOf(backslash) >= 0 ? key.replace(backslash, '/') : key;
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
     * 从原始文件名推测可读标题：去掉扩展名、发布组方括号/圆括号、年份与分辨率编码噪点。
     * 等价旧实现的三条清理规则（括号整体删除、分隔符包围的年份删除、噪点词删除）。
     */
    public static String titleFrom(String raw) {
        if (raw == null || raw.isBlank()) {
            return raw;
        }
        String t = stem(raw);
        t = removeBracketed(t, '[', ']');
        t = removeBracketed(t, '(', ')');
        t = removeDelimitedYears(t);
        StringBuilder out = new StringBuilder();
        for (String word : splitTokens(t)) {
            if (word.isEmpty() || isNoise(word)) {
                continue;
            }
            if (out.length() > 0) {
                out.append(' ');
            }
            out.append(word);
        }
        String cleaned = out.toString().trim();
        return cleaned.isEmpty() ? raw : cleaned;
    }

    /** 删除成对括号及其内容（不成对时原样保留） */
    private static String removeBracketed(String s, char open, char close) {
        StringBuilder out = new StringBuilder();
        int i = 0;
        while (i < s.length()) {
            char c = s.charAt(i);
            if (c == open) {
                int depth = 1;
                int j = i + 1;
                while (j < s.length() && depth > 0) {
                    char d = s.charAt(j);
                    if (d == open) {
                        depth++;
                    } else if (d == close) {
                        depth--;
                    }
                    j++;
                }
                if (depth == 0) {
                    i = j;
                    continue;
                }
                // 不成对：当作普通字符
            }
            out.append(c);
            i++;
        }
        return out.toString();
    }

    /** 删除被分隔符（. _ - 空格）两侧包围的四位年份（片名《2012》这类裸年份保留） */
    private static String removeDelimitedYears(String s) {
        StringBuilder out = new StringBuilder();
        int i = 0;
        while (i < s.length()) {
            char c = s.charAt(i);
            boolean digitRun = c >= '0' && c <= '9';
            if (digitRun) {
                int j = i;
                while (j < s.length() && s.charAt(j) >= '0' && s.charAt(j) <= '9') {
                    j++;
                }
                String run = s.substring(i, j);
                boolean yearLike = run.length() == 4
                        && (run.startsWith("19") || run.startsWith("20"));
                boolean leftOk = i > 0 && isSeparator(s.charAt(i - 1));
                boolean rightOk = j < s.length() && isSeparator(s.charAt(j));
                if (yearLike && leftOk && rightOk) {
                    out.append(' ');
                    i = j;
                    continue;
                }
                out.append(run);
                i = j;
                continue;
            }
            out.append(c);
            i++;
        }
        return out.toString();
    }

    private static boolean isSeparator(char c) {
        return SEPARATORS.indexOf(c) >= 0;
    }

    private static boolean isNoise(String word) {
        String w = word.toLowerCase(Locale.ROOT);
        if (NOISE_WORDS.contains(w)) {
            return true;
        }
        // 3~4 位数字 + p（1080p / 720p / 2160p）
        int len = w.length();
        if (len >= 3 && len <= 4 && w.charAt(len - 1) == 'p') {
            boolean digits = true;
            for (int k = 0; k < len - 1; k++) {
                if (w.charAt(k) < '0' || w.charAt(k) > '9') {
                    digits = false;
                    break;
                }
            }
            if (digits) {
                return true;
            }
        }
        return false;
    }

    private static String[] splitTokens(String s) {
        java.util.List<String> out = new java.util.ArrayList<>();
        StringBuilder cur = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (isSeparator(c)) {
                if (cur.length() > 0) {
                    out.add(cur.toString());
                    cur.setLength(0);
                }
                continue;
            }
            cur.append(c);
        }
        if (cur.length() > 0) {
            out.add(cur.toString());
        }
        return out.toArray(new String[0]);
    }
}
