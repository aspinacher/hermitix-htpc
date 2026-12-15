package com.bb_docs.hermitix.book.service;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * BOO-21 有声书章节探测（对齐 media 域 Q-P17c MediaProbeService 先例）：
 * ffprobe 抽 **章节与总时长**（m4b 章节轨 / mp3 ID3 章节帧 / 无章节容器）。
 *
 * <p>口径：
 * <ul>
 *   <li>**零新增依赖**：ffprobe 是**外部二进制**（与 media 转码同口径：配置项 probe.ffprobe +
 *       PATH 查找，服务端容器内已有 ffmpeg/ffprobe → 探测依赖面相同；本模块不安装任何东西，
 *       pom 零新增——依赖裁决门满足）；</li>
 *   <li>输入 = S3 **内网**预签名直链（BookStorage.presignGetInternal，与 media 探测同源；
 *       ffprobe 在服务端进程内执行，不得走对外 endpoint）；</li>
 *   <li>章节解析为**纯函数**（parseProbeJson/parseTimeSeconds）→ 可单测（测试环境无需 ffprobe 二进制）；
 *       正则行逐字复制自已验收的 media MediaProbeService（同语义同 proven）；</li>
 *   <li>解析失败 / 二进制缺失 / 超时 → **显式错误**（端点层收口 502，禁编造章节）；
 *       容器确无章节 → 空列表（**正常态，非失败**）；</li>
 *   <li>缓存 = 进程内 TTL（probe.cache-ttl-seconds，默认 300，0=关闭）；**不落库**——与 media
 *       两级缓存（进程内+DB 表）的差异依据：book 域无扫描批量探测需求，按需探测 + 进程内复用
 *       在家庭规模已足，避免 media_probe_cache 式半接线数据层（零新表 → 零新迁移，
 *       book Flyway 停在 V7，不占 V8）；</li>
 *   <li>probe() 非 final = 端点测试缝（注入固定结果 / 故障注入，见 BookAudioChaptersEndpointTest）。</li>
 * </ul>
 */
public class BookAudioProbeService {

    /** 探测超时（秒）——超时不视为成功。 */
    private static final long PROBE_TIMEOUT_SECONDS = 20L;

    /** ffprobe JSON：章节数组键。 */
    private static final String KEY_CHAPTERS = "chapters";

    /** ffprobe JSON：章节字段候选（不同版本键名有差异 → 容错取值，**取不到即缺失**）。 */
    private static final Pattern FIELD_ID = Pattern.compile("\\\"id\\\"\\s*:\\s*(-?[0-9]+)");
    private static final Pattern FIELD_TITLE = Pattern.compile("\\\"title\\\"\\s*:\\s*\\\"((?:\\\\.|[^\\\"\\\\])*)");
    private static final Pattern FIELD_START = Pattern.compile("\\\"start_time\\\"\\s*:\\s*\\\"([^\\\"]*)\\\"");
    private static final Pattern FIELD_END = Pattern.compile("\\\"end_time\\\"\\s*:\\s*\\\"([^\\\"]*)\\\"");

    /** 单章节（标题可空；起止秒可空 → **禁猜**）。 */
    public record Chapter(int index, String title, Double startSeconds, Double endSeconds) {
    }

    /** 探测结果（章节 + 总时长秒；缺失项为 null → **禁编造**）。 */
    public record ProbeResult(List<Chapter> chapters, Integer durationSeconds) {
    }

    /** 进程内缓存条目（章节派自不可变对象 → TTL 复用已足）。 */
    private record CacheEntry(ProbeResult result, long expiresAtMillis) {
    }

    /** 缓存（key=S3 对象键；static 共享——同进程多探测实例复用同一批结果）。 */
    private static final ConcurrentHashMap<String, CacheEntry> CACHE = new ConcurrentHashMap<>();

    /** 新鲜度规则（纯函数，可单测）：未过期且缓存启用。 */
    public static boolean isFresh(long expiresAtMillis, long nowMillis, long ttlMillis) {
        if (ttlMillis <= 0L) {
            return false;
        }
        return nowMillis < expiresAtMillis;
    }

    /** 清除单个对象键的缓存探测结果（书删除后调用，防陈旧章节继续服务）。 */
    public static void invalidate(String objectKey) {
        CACHE.remove(objectKey);
    }

    /** 清除全部缓存探测结果（测试辅助 / 手动刷新）。 */
    public static void invalidateAll() {
        CACHE.clear();
    }

    private final BookConfig cfg;
    private final BookStorage storage;

    public BookAudioProbeService(BookConfig cfg, BookStorage storage) {
        this.cfg = cfg;
        this.storage = storage;
    }

    /**
     * 探测有声书（ffprobe：章节 + 时长）。
     *
     * @param objectKey S3 对象键
     * @return 探测结果（章节可能为空列表 → 容器无章节）
     * @throws IllegalStateException 二进制缺失 / 超时 / 输出不可解析（**显式失败**）
     */
    public ProbeResult probe(String objectKey) {
        long ttlMillis = cfg.probeCacheTtlSeconds() * 1000L;
        long now = System.currentTimeMillis();
        // 缓存优先（进程内 TTL）；失败不缓存（重试仍可行）。
        CacheEntry cached = CACHE.get(objectKey);
        if (cached != null) {
            if (isFresh(cached.expiresAtMillis(), now, ttlMillis)) {
                return cached.result();
            }
            CACHE.remove(objectKey, cached);
        }
        String url = storage.presignGetInternal(objectKey, cfg.s3PresignTtl());
        List<String> cmd = List.of(
                cfg.ffprobePath(),
                "-v", "error",
                "-print_format", "json",
                "-show_chapters",
                "-show_entries", "format=duration",
                url);
        String output;
        try {
            Process process = new ProcessBuilder(cmd).redirectErrorStream(true).start();
            StringBuilder sink = new StringBuilder();
            try (BufferedReader reader = new BufferedReader(
                    new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = reader.readLine()) != null) {
                    sink.append(line).append('\n');
                }
            }
            if (!process.waitFor(PROBE_TIMEOUT_SECONDS, TimeUnit.SECONDS)) {
                process.destroyForcibly();
                throw new IllegalStateException("ffprobe 探测超时（>" + PROBE_TIMEOUT_SECONDS + "s）");
            }
            int code = process.exitValue();
            output = sink.toString();
            if (code != 0) {
                throw new IllegalStateException("ffprobe 退出码 " + code + ": " + firstLine(output));
            }
        } catch (java.io.IOException error) {
            throw new IllegalStateException("ffprobe 不可用（配置 " + cfg.ffprobePath() + "）: " + error.getMessage(), error);
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("ffprobe 探测被中断", error);
        }
        ProbeResult result = parseProbeJson(output);
        // 仅缓存成功探测（空章节列表也是有效成功）。
        if (ttlMillis > 0L) {
            CACHE.put(objectKey, new CacheEntry(result, System.currentTimeMillis() + ttlMillis));
        }
        return result;
    }

    /**
     * ffprobe JSON → 探测结果（**纯函数**，可单测）。
     *
     * <p>容错：章节数组缺失 → **空列表**（容器无章节，**不是失败**）；JSON 完全不可解析 → **显式失败**。
     */
    public static ProbeResult parseProbeJson(String json) {
        if (json == null || json.trim().isEmpty()) {
            throw new IllegalStateException("ffprobe 输出为空");
        }
        if (!json.trim().startsWith("{") || !json.trim().endsWith("}")) {
            throw new IllegalStateException("ffprobe 输出不是 JSON 对象");
        }
        String chaptersBlock = extractBlock(json, KEY_CHAPTERS);
        List<Chapter> chapters = new ArrayList<>();
        if (chaptersBlock != null) {
            for (String entry : splitObjects(chaptersBlock)) {
                chapters.add(parseChapter(entry, chapters.size()));
            }
        }
        return new ProbeResult(
                chapters,
                parseIntField(json, "\\\"duration\\\"\\s*:\\s*\\\"?([0-9]+(?:\\.[0-9]+)?)"));
    }

    private static Chapter parseChapter(String entry, int fallbackIndex) {
        Integer id = parseIntField(entry, FIELD_ID.pattern());
        Double start = parseTimeField(entry, FIELD_START.pattern());
        Double end = parseTimeField(entry, FIELD_END.pattern());
        String title = parseStringField(entry, FIELD_TITLE.pattern());
        return new Chapter(id == null ? fallbackIndex : id, title, start, end);
    }

    /** 取出 JSON 中某数组键的内容（`[...]`）；无该键 → null。 */
    private static String extractBlock(String json, String key) {
        Matcher matcher = Pattern.compile("\\\"" + Pattern.quote(key) + "\\\"\\s*:\\s*\\[").matcher(json);
        if (!matcher.find()) {
            return null;
        }
        int start = matcher.end() - 1;
        int depth = 0;
        boolean inString = false;
        boolean escaped = false;
        for (int index = start; index < json.length(); index++) {
            char ch = json.charAt(index);
            if (inString) {
                if (escaped) {
                    escaped = false;
                } else if (ch == '\\') {
                    escaped = true;
                } else if (ch == '"') {
                    inString = false;
                }
                continue;
            }
            if (ch == '"') {
                inString = true;
            } else if (ch == '[') {
                depth++;
            } else if (ch == ']') {
                depth--;
                if (depth == 0) {
                    return json.substring(start + 1, index);
                }
            }
        }
        return null;
    }

    /** 拆出数组中的各个 `{...}` 对象片段（嵌套对象按深度配对）。 */
    private static List<String> splitObjects(String block) {
        List<String> out = new ArrayList<>();
        int depth = 0;
        int start = -1;
        boolean inString = false;
        boolean escaped = false;
        for (int index = 0; index < block.length(); index++) {
            char ch = block.charAt(index);
            if (inString) {
                if (escaped) {
                    escaped = false;
                } else if (ch == '\\') {
                    escaped = true;
                } else if (ch == '"') {
                    inString = false;
                }
                continue;
            }
            if (ch == '"') {
                inString = true;
            } else if (ch == '{') {
                if (depth == 0) {
                    start = index;
                }
                depth++;
            } else if (ch == '}') {
                depth--;
                if (depth == 0 && start >= 0) {
                    out.add(block.substring(start, index + 1));
                    start = -1;
                }
            }
        }
        return out;
    }

    /**
     * ffprobe 时间值 → 秒（纯函数）。
     *
     * <p>合法形态（真实 ffprobe 输出）：{@code "2.000000"} 纯秒；{@code "00:00:18.500000"}
     * HH:MM:SS.frac（章节形态）；小时位保留。非法 → null（**不猜**）。
     */
    public static Double parseTimeSeconds(String raw) {
        if (raw == null) {
            return null;
        }
        String value = raw.trim();
        if (value.isEmpty()) {
            return null;
        }
        if (!value.contains(":")) {
            try {
                return Double.parseDouble(value);
            } catch (NumberFormatException error) {
                return null;
            }
        }
        String[] parts = value.split(":");
        if (parts.length < 2 || parts.length > 3) {
            return null;
        }
        double total = 0.0;
        for (String part : parts) {
            try {
                total = total * 60.0 + Double.parseDouble(part);
            } catch (NumberFormatException error) {
                return null;
            }
        }
        return total;
    }

    /** 解析带引号的 ffprobe 时间字段（缺失/非法 → null）。 */
    private static Double parseTimeField(String text, String regex) {
        Matcher matcher = Pattern.compile(regex).matcher(text);
        if (!matcher.find()) {
            return null;
        }
        return parseTimeSeconds(matcher.group(1));
    }

    private static Integer parseIntField(String text, String regex) {
        Double value = parseDoubleField(text, regex);
        return value == null ? null : (int) Math.round(value);
    }

    private static Double parseDoubleField(String text, String regex) {
        Matcher matcher = Pattern.compile(regex).matcher(text);
        if (!matcher.find()) {
            return null;
        }
        try {
            return Double.parseDouble(matcher.group(1));
        } catch (NumberFormatException error) {
            return null;
        }
    }

    private static String parseStringField(String text, String regex) {
        Matcher matcher = Pattern.compile(regex).matcher(text);
        if (!matcher.find()) {
            return null;
        }
        String value = matcher.group(1);
        return value.replace("\\\"", "\"").replace("\\\\", "\\");
    }

    private static String firstLine(String text) {
        if (text == null) {
            return "";
        }
        int index = text.indexOf('\n');
        return index < 0 ? text.trim() : text.substring(0, index).trim();
    }
}
