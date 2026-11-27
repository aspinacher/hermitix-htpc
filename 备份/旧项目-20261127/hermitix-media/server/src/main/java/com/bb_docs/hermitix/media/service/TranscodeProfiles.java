package com.bb_docs.hermitix.media.service;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * 转码 profile 注册表：把「profile 名 → ffmpeg 参数 + 输出形态」做成声明式配置，
 * 新增 profile（如 HEVC / 4K / 自定义码率）无需改代码，改配置即可。
 *
 * <h3>配置格式</h3>
 * <pre>
 * transcode.profiles.<name>.type=mp4|hls|frames
 * transcode.profiles.<name>.args=编码参数（shell 风格，支持单双引号）
 * transcode.profiles.<name>.containerArgs=可选，覆盖该类型的默认容器参数
 * transcode.profiles.<name>.output=可选，覆盖默认输出路径模板
 * </pre>
 *
 * <p>示例：
 * <pre>
 * transcode.profiles.faststart.type=mp4
 * transcode.profiles.faststart.args=-c copy -movflags +faststart
 *
 * transcode.profiles.hls_1080_hevc.type=hls
 * transcode.profiles.hls_1080_hevc.args=-vf scale=-2:1080 -c:v libx265 -b:v 4M -c:a aac -b:a 128k
 * </pre>
 *
 * <p>环境变量同样支持：{@code TRANSCODE_PROFILES_FASTSTART_ARGS="-c copy -movflags +faststart"}。
 * 只要定义了任意一个 profile，就整体替换内置默认集（用户配置优先，不与默认集合并）。
 */
public final class TranscodeProfiles {

    /** 输出形态：决定输出路径模板与容器默认参数 */
    public enum Type {
        /** 单文件封装（如 mp4/mkv），默认输出 output.mp4 */
        MP4("mp4", List.of(), "output.mp4"),
        /** HLS 分片，默认输出 index.m3u8 + seg_%03d.ts */
        HLS("hls",
                List.of("-f", "hls", "-hls_time", "6", "-hls_playlist_type", "vod",
                        "-hls_segment_filename", "seg_%03d.ts"),
                "index.m3u8"),
        /** 帧序列（缩略图/截图），默认输出 frames/%04d.jpg */
        FRAMES("frames", List.of(), "frames/%04d.jpg");

        private final String key;
        private final List<String> containerArgs;
        private final String defaultOutput;

        Type(String key, List<String> containerArgs, String defaultOutput) {
            this.key = key;
            this.containerArgs = containerArgs;
            this.defaultOutput = defaultOutput;
        }

        public String key() { return key; }
        public List<String> containerArgs() { return containerArgs; }
        public String defaultOutput() { return defaultOutput; }

        public static Type parse(String s) {
            String v = s == null ? "" : s.trim().toLowerCase(Locale.ROOT);
            for (Type t : values()) {
                if (t.key.equals(v)) return t;
            }
            // 常见别名
            if (v.equals("frames") || v.equals("thumb") || v.equals("image")) return FRAMES;
            throw new IllegalArgumentException("未知转码类型: " + s + "（可用: mp4|hls|frames）");
        }
    }

    /** 单个 profile 定义 */
    public record Profile(String name, Type type, List<String> args,
                          List<String> containerArgs, String output) {

        /** 输出模板是否指向子目录（需提前创建） */
        public boolean outputInSubDir() {
            return output.indexOf('/') >= 0;
        }
    }

    private final Map<String, Profile> byName;

    private TranscodeProfiles(Map<String, Profile> byName) {
        this.byName = byName;
    }

    public Profile get(String name) {
        return byName.get(name);
    }

    public List<String> names() {
        return List.copyOf(byName.keySet());
    }

    // ---------------- 解析 ----------------

    private static final String PREFIX = "transcode.profiles.";

    /**
     * 从合并视图（properties + 环境变量覆盖）构造 profile 注册表。
     *
     * @param settings key 为配置键（点分隔），如 {@code transcode.proiles.faststart.args}
     */
    public static TranscodeProfiles load(Map<String, String> settings) {
        Map<String, Map<String, String>> grouped = new LinkedHashMap<>();
        settings.forEach((key, value) -> {
            if (!key.startsWith(PREFIX)) return;
            String rest = key.substring(PREFIX.length());
            int dot = rest.indexOf('.');
            if (dot <= 0 || dot == rest.length() - 1) return;
            String name = rest.substring(0, dot);
            String attr = rest.substring(dot + 1);
            grouped.computeIfAbsent(name, k -> new LinkedHashMap<>()).put(attr, value);
        });

        if (grouped.isEmpty()) {
            return new TranscodeProfiles(defaults());
        }
        Map<String, Profile> out = new LinkedHashMap<>();
        grouped.forEach((name, attrs) -> out.put(name, build(name, attrs)));
        return new TranscodeProfiles(out);
    }

    private static Profile build(String name, Map<String, String> attrs) {
        String typeRaw = attrs.getOrDefault("type", Type.MP4.key());
        Type type = Type.parse(typeRaw);
        List<String> args = tokenize(attrs.getOrDefault("args", ""));
        List<String> containerArgs = attrs.containsKey("containerArgs")
                ? tokenize(attrs.get("containerArgs"))
                : type.containerArgs();
        String output = attrs.getOrDefault("output", type.defaultOutput());
        return new Profile(name, type, args, containerArgs, output);
    }

    /** 内置默认集（与配置默认值一致，保证不配也能跑） */
    public static Map<String, Profile> defaults() {
        Map<String, Profile> m = new LinkedHashMap<>();
        m.put("faststart", new Profile("faststart", Type.MP4,
                List.of("-c", "copy", "-movflags", "+faststart"), List.of(), "output.mp4"));
        m.put("hls_1080", new Profile("hls_1080", Type.HLS,
                List.of("-vf", "scale=-2:1080", "-c:v", "libx264", "-b:v", "4M",
                        "-c:a", "aac", "-b:a", "128k"),
                Type.HLS.containerArgs(), "index.m3u8"));
        m.put("hls_720", new Profile("hls_720", Type.HLS,
                List.of("-vf", "scale=-2:720", "-c:v", "libx264", "-b:v", "2M",
                        "-c:a", "aac", "-b:a", "128k"),
                Type.HLS.containerArgs(), "index.m3u8"));
        m.put("hls_480", new Profile("hls_480", Type.HLS,
                List.of("-vf", "scale=-2:480", "-c:v", "libx264", "-b:v", "1M",
                        "-c:a", "aac", "-b:a", "96k"),
                Type.HLS.containerArgs(), "index.m3u8"));
        m.put("thumb", new Profile("thumb", Type.FRAMES,
                List.of("-vf", "select='not(mod(n,300))',scale=320:-1", "-vsync", "vfr"),
                List.of(), "frames/%04d.jpg"));
        return m;
    }

    private TranscodeProfiles() {
        this(defaults());
    }

    // ---------------- shell 风格 tokenize ----------------

    /**
     * 按 shell 习惯切分参数字符串：单双引号内的空格保留、引号本身被吃掉。
     * 例：{@code -vf "select='not(mod(n,300))',scale=320:-1"} →
     * [{@code -vf}, {@code select=not(mod(n,300)),scale=320:-1}]。
     */
    public static List<String> tokenize(String s) {
        if (s == null || s.isBlank()) {
            return List.of();
        }
        List<String> out = new ArrayList<>();
        StringBuilder cur = new StringBuilder();
        boolean has = false;
        boolean inSingle = false;
        boolean inDouble = false;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (inSingle) {
                if (c == '\'') inSingle = false;
                else cur.append(c);
                continue;
            }
            if (inDouble) {
                if (c == '"') inDouble = false;
                else if (c == '\\' && i + 1 < s.length() && s.charAt(i + 1) == '"') {
                    cur.append('"');
                    i++;
                } else cur.append(c);
                continue;
            }
            if (c == '\'') { inSingle = true; has = true; continue; }
            if (c == '"') { inDouble = true; has = true; continue; }
            if (c == '\\' && i + 1 < s.length()) {
                cur.append(s.charAt(++i));
                has = true;
                continue;
            }
            if (Character.isWhitespace(c)) {
                if (has) {
                    out.add(cur.toString());
                    cur.setLength(0);
                    has = false;
                }
                continue;
            }
            cur.append(c);
            has = true;
        }
        if (has) out.add(cur.toString());
        return out;
    }

    private static final List<String> EMPTY = List.of();
    static {
        EMPTY.size();
    }
}