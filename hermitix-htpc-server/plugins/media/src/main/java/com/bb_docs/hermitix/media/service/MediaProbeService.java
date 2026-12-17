package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;

/**
 * 媒体探测（Q-P17c 路径 A）：ffprobe 抽**章节**与**容器元数据**。
 *
 * <p>口径：
 * <ul>
 *   <li>**零新增依赖**：ffprobe 是**外部二进制**（与既有 ffmpeg 同一口径：配置项 + PATH 查找，
 *       服务端容器内已有 ffmpeg → 探测依赖面相同）；**本模块不安装任何东西**；</li>
 *   <li>输入 = S3 **内网**预签名直链（与 ffmpeg 转码输入同源，`presignGetInternal`）；</li>
 *   <li>章节解析为**纯函数**（`parseChaptersJson`）→ 可单测；</li>
 *   <li>解析失败 / 无章节 / 二进制缺失 → **显式错误或空结果 + 原因**（**禁编造章节**）；</li>
 *   <li>每次调用都探测（**无缓存**）→ 缓存属性能项，登记待补。</li>
 * </ul>
 */
public final class MediaProbeService {

    /** 探测超时（秒）——超时不视为成功。 */
    private static final long PROBE_TIMEOUT_SECONDS = 20L;

    /** ffprobe JSON：章节数组键。 */
    private static final String KEY_CHAPTERS = "chapters";

    // 第279轮·BE-01：章节字段（id/title/start_time/end_time）与容器元数据一律 Jackson readTree 结构化取值
    // （底层库已在且本文件缓存序列化已在用——统一标准；手搓正则 + 括号深度分词器已删除）。
    // 容错语义保持：不同 ffprobe 版本键名有差异 → 取不到即缺失（null/空列表），绝不编造。

    private final DataAccess data;
    private final MediaPluginConfig cfg;
    private final MediaStorage storage;
    /** Jackson mapper：ffprobe JSON 解析（BE-01）+ 跨进程缓存 payload 序列化（仓库既有依赖）。 */
    private static final ObjectMapper JSON = new ObjectMapper();

    /**
     * Q-P17c-C: process-local probe cache (shared across service instances).
     *
     * <p>Why process-local: chapters are derived from immutable media files -> a TTL cache is enough;
     * no new table and no migration (avoid a half-wired data layer). Key = S3 object key.
     */
    private static final java.util.concurrent.ConcurrentHashMap<String, CacheEntry> CACHE =
            new java.util.concurrent.ConcurrentHashMap<>();

    /** Cache entry (probe result + expiry timestamp in epoch millis). */
    public record CacheEntry(ProbeResult result, long expiresAtMillis) {
    }

    /** Freshness rule (pure function, unit-testable): not expired and caching enabled. */
    public static boolean isFresh(long expiresAtMillis, long nowMillis, long ttlMillis) {
        if (ttlMillis <= 0L) {
            return false;
        }
        return nowMillis < expiresAtMillis;
    }

    /** Drop the cached probe result for one object key (called when the media is deleted). */
    public static void invalidate(String objectKey) {
        CACHE.remove(objectKey);
    }

    /** Drop all cached probe results (test helper / manual refresh). */
    public static void invalidateAll() {
        CACHE.clear();
    }

    public MediaProbeService(DataAccess data, MediaPluginConfig cfg, MediaStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    /** 探测结果（章节 + 容器元数据；缺失项为 null → **禁编造**）。 */
    public record ProbeResult(List<MediaChapter> chapters,
                              Integer duration,
                              Integer width,
                              Integer height,
                              String codecVideo,
                              String codecAudio,
                              Integer bitrate) {
    }

    /** 单章节（标题可空；起止秒可空 → **禁猜**）。 */
    public record MediaChapter(int index, String title, Double startSeconds, Double endSeconds) {
    }

    /**
     * 探测媒体（ffprobe）。
     *
     * @param objectKey S3 对象键
     * @return 探测结果（章节可能为空列表 → 容器无章节）
     * @throws IllegalStateException 二进制缺失 / 超时 / 输出不可解析（**显式失败**）
     */
    public ProbeResult probe(String objectKey) {
        // Q-P17c-C: cache first (process-local, TTL); failures are NOT cached (retry stays possible).
        long ttlMillis = cfg.probeCacheTtlSeconds() * 1000L;
        long now = System.currentTimeMillis();
        // Q-P17c-C2: lazy housekeeping (no new resident timer/thread) -> expired rows never accumulate.
        cleanupExpiredEntries(now, ttlMillis);
        CacheEntry cached = CACHE.get(objectKey);
        if (cached != null) {
            if (isFresh(cached.expiresAtMillis(), now, ttlMillis)) {
                return cached.result();
            }
            CACHE.remove(objectKey, cached);
        }
        // Q-P17c-C1: second level = cross-process cache (DB); a restart can still reuse the probe.
        ProbeResult fromDb = readDatabaseCache(objectKey, now, ttlMillis);
        if (fromDb != null) {
            CACHE.put(objectKey, new CacheEntry(fromDb, now + ttlMillis));
            return fromDb;
        }
        String url = storage.presignGetInternal(objectKey, cfg.s3PresignTtl());
        List<String> cmd = List.of(
                cfg.ffprobePath(),
                "-v", "error",
                "-print_format", "json",
                "-show_chapters",
                "-show_entries", "format=duration,size,bit_rate:stream=width,height,codec_name",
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
        // Cache only successful probes (an empty chapter list is a valid success).
        if (ttlMillis > 0L) {
            long expiresAt = System.currentTimeMillis() + ttlMillis;
            CACHE.put(objectKey, new CacheEntry(result, expiresAt));
            writeDatabaseCache(objectKey, result, expiresAt);
        }
        return result;
    }

    /** Last DB cleanup timestamp (epoch millis); used to throttle the DELETE. */
    private static final java.util.concurrent.atomic.AtomicLong LAST_DB_CLEANUP =
            new java.util.concurrent.atomic.AtomicLong(0L);

    /** Minimum interval between two DB cleanups (millis) when the TTL is smaller. */
    private static final long MIN_DB_CLEANUP_INTERVAL_MILLIS = 60_000L;

    /**
     * Lazy housekeeping: drop every expired process-local entry and (throttled) the expired DB rows.
     *
     * <p>Why lazy: no new resident timer or thread (the client already avoids those); the probe path is
     * the only place that grows the cache, so cleaning there is enough.
     */
    private void cleanupExpiredEntries(long nowMillis, long ttlMillis) {
        CACHE.entrySet().removeIf(entry -> !isFresh(entry.getValue().expiresAtMillis(), nowMillis, ttlMillis));
        if (data == null || !cleanupDue(LAST_DB_CLEANUP.get(), nowMillis, ttlMillis)) {
            return;
        }
        try {
            data.mapper(com.bb_docs.hermitix.media.mapper.MediaProbeCacheMapper.class)
                    .deleteExpired(nowMillis);
            LAST_DB_CLEANUP.set(nowMillis);
        } catch (RuntimeException ignored) {
            // Housekeeping is best effort; a failed cleanup must never break probing.
        }
    }

    /** Whether a DB cleanup is due (pure function, unit-testable). */
    public static boolean cleanupDue(long lastCleanupMillis, long nowMillis, long ttlMillis) {
        long interval = Math.max(ttlMillis, MIN_DB_CLEANUP_INTERVAL_MILLIS);
        return nowMillis - lastCleanupMillis >= interval;
    }

    /** Read the cross-process cache row (null when absent / expired / unreadable). */
    private ProbeResult readDatabaseCache(String objectKey, long nowMillis, long ttlMillis) {
        if (data == null || ttlMillis <= 0L) {
            return null;
        }
        try {
            com.bb_docs.hermitix.media.model.MediaProbeCache row =
                    data.mapper(com.bb_docs.hermitix.media.mapper.MediaProbeCacheMapper.class)
                            .findByKey(objectKey);
            if (row == null || row.getPayload() == null || row.getExpiresAt() == null) {
                return null;
            }
            if (!isFresh(row.getExpiresAt(), nowMillis, ttlMillis)) {
                return null;
            }
            return JSON.readValue(row.getPayload(), ProbeResult.class);
        } catch (RuntimeException | java.io.IOException ignored) {
            // A broken cache row must never break probing (fall through to a fresh probe).
            return null;
        }
    }

    /** Write the cross-process cache row (best effort; failures do not break the response). */
    private void writeDatabaseCache(String objectKey, ProbeResult result, long expiresAt) {
        if (data == null) {
            return;
        }
        try {
            String payload = JSON.writeValueAsString(result);
            data.mapper(com.bb_docs.hermitix.media.mapper.MediaProbeCacheMapper.class)
                    .upsert(objectKey, payload, expiresAt);
        } catch (RuntimeException | java.io.IOException ignored) {
            // Cache write is an optimisation, never a precondition for serving the result.
        }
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
        JsonNode root;
        try {
            root = JSON.readTree(json);
        } catch (java.io.IOException unparseable) {
            throw new IllegalStateException("ffprobe 输出不可解析: " + unparseable.getMessage(), unparseable);
        }
        List<MediaChapter> chapters = new ArrayList<>();
        JsonNode chaptersNode = root.get(KEY_CHAPTERS);
        if (chaptersNode != null && chaptersNode.isArray()) {
            for (JsonNode entry : chaptersNode) {
                chapters.add(parseChapter(entry, chapters.size()));
            }
        }
        // 容器元数据口径：duration/bit_rate 为 format 级字段（ffprobe -show_entries format=...）；
        // width/height/codec_name 为 stream 级字段（按数组序取首个有效值，对齐旧正则「文档序首个命中」）。
        return new ProbeResult(
                chapters,
                intFromNode(root.path("format").get("duration")),
                firstStreamInt(root, "width"),
                firstStreamInt(root, "height"),
                firstStreamString(root, "codec_name"),
                null,
                intFromNode(root.path("format").get("bit_rate")));
    }

    private static MediaChapter parseChapter(JsonNode entry, int fallbackIndex) {
        // 容错：id/title/start_time/end_time 键名版本差异 → 取不到即缺失（原注释语义保持）。
        JsonNode idNode = entry.get("id");
        Integer id = idNode != null && idNode.isNumber() ? idNode.asInt() : null;
        Double start = timeFromNode(entry.get("start_time"));
        Double end = timeFromNode(entry.get("end_time"));
        JsonNode titleNode = entry.get("title");
        String title = titleNode != null && titleNode.isTextual() ? titleNode.asText() : null;
        return new MediaChapter(id == null ? fallbackIndex : id, title, start, end);
    }

    /** 章节起止时间字段（ffprobe 输出带引号秒数或 HH:MM:SS.frac）；缺失/非法 → null（禁猜）。 */
    private static Double timeFromNode(JsonNode node) {
        if (node == null || !node.isTextual()) {
            return null;
        }
        return parseTimeSeconds(node.asText());
    }

    /** 容器元数据整数段（duration/bit_rate：ffprobe 多为带引号小数字，亦容忍不带引号数字）；缺失/非法 → null。 */
    private static Integer intFromNode(JsonNode node) {
        if (node == null || node.isNull()) {
            return null;
        }
        double value;
        if (node.isNumber()) {
            value = node.asDouble();
        } else if (node.isTextual()) {
            try {
                value = Double.parseDouble(node.asText().trim());
            } catch (NumberFormatException invalid) {
                return null;
            }
        } else {
            return null;
        }
        return (int) Math.round(value);
    }

    /** width/height：streams 数组按序取首个有效值（对齐旧正则全文档首个命中的口径）。 */
    private static Integer firstStreamInt(JsonNode root, String field) {
        JsonNode streams = root.get("streams");
        if (streams == null || !streams.isArray()) {
            return null;
        }
        for (JsonNode stream : streams) {
            Integer value = intFromNode(stream.get(field));
            if (value != null) {
                return value;
            }
        }
        return null;
    }

    /** codec_name：streams 数组按序取首个字符串值。 */
    private static String firstStreamString(JsonNode root, String field) {
        JsonNode streams = root.get("streams");
        if (streams == null || !streams.isArray()) {
            return null;
        }
        for (JsonNode stream : streams) {
            JsonNode value = stream.get(field);
            if (value != null && value.isTextual()) {
                return value.asText();
            }
        }
        return null;
    }

    /**
     * Parse an ffprobe time value into seconds (pure function).
     *
     * <p>Accepted forms (real ffprobe output):
     * <ul>
     *   <li>{@code "2.000000"} - plain seconds;</li>
     *   <li>{@code "00:00:18.500000"} - HH:MM:SS.frac (the chapter form);</li>
     *   <li>{@code "00:01:04.000000"} - hours above one are kept.</li>
     * </ul>
     *
     * <p>Why not a plain number regex: {@code "00:00:18.500000"} would match the leading
     * {@code 00} and silently become 0.0 (wrong value, not a missing value).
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

    private static String firstLine(String text) {
        if (text == null) {
            return "";
        }
        int index = text.indexOf('\n');
        return index < 0 ? text.trim() : text.substring(0, index).trim();
    }
}
