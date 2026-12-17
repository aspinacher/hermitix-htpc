package com.bb_docs.hermitix.music.service;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Locale;
import java.util.concurrent.TimeUnit;

/**
 * MUS-02 刮削完整率——duration 补全解析器（第279轮·BE-02：手搓容器头解析 → ffprobe 路线）。
 *
 * <p>口径（对齐 media「禁编造」纪律）：解析不出=返回 null，由 enrich 计入 unsupported，绝不猜值；
 * ffprobe 不可用/超时/失败 → 同样返回 null（诚实降级），绝不抛断 enrich 主流程。
 *
 * <p>替换旧 314 行手搓 wav/flac/m4a/mp3 容器头解析器的原因：
 * <ul>
 *   <li>旧解析器自限 wav/flac/m4a/mp4/mp3（自述不支持 ogg/oga/opus/wma/aac/ape），且 FLAC STREAMINFO
 *       总采样数字节窗错位——实测 2 秒真实文件旧实现读出 91304 秒（等价性回归见
 *       MusicAudioDurationEquivalenceTest，旧实现副本存于测试树 LegacyMusicAudioDuration）；</li>
 *   <li>ffprobe 路线复用 media 先例（MediaProbeService：配置项 + PATH 查找、ProcessBuilder + 超时、
 *       JSON 用 Jackson），ffprobe 能力内 ogg/opus/wma/aac 等格式均可出时长；</li>
 *   <li>输入路径保持 enrich 现有存储访问缝不变（MusicStorage.read 全量字节 → ByteReader 缝）：
 *       字节写临时文件交 ffprobe 本地探测，不改 S3 访问口径。</li>
 * </ul>
 *
 * <p>返回整秒（向下取整）；null=ffprobe 不可用/探测失败/时长缺失（流式未知不猜）。
 */
public final class MusicAudioDuration {

    /** 探测超时（秒）——与 media 探测超时同口径；超时不视为成功（降级 null）。 */
    private static final long PROBE_TIMEOUT_SECONDS = 20L;

    /** Jackson mapper（仓库既有依赖；宿主 fat jar 提供，PluginClassLoader parent-first）。 */
    private static final ObjectMapper JSON = new ObjectMapper();

    /**
     * ffprobe 路径（配置项 + PATH 查找，与 media probe.ffprobe 同口径）。
     * MusicPlugin.start 以 MusicConfig.ffprobePath() 装配；缺省走 PATH。
     */
    private static volatile String ffprobePath = "ffprobe";

    private MusicAudioDuration() {
    }

    /** 装配 ffprobe 路径（插件启动调用；测试缝）。空白=回退 PATH 查找。 */
    public static void configureFfprobePath(String path) {
        ffprobePath = path == null || path.isBlank() ? "ffprobe" : path.trim();
    }

    /**
     * 按文件字节解析时长（整秒，向下取整）。
     *
     * @param format 扫描落库的小写扩展名（仅作 ffprobe 的扩展名提示；时长由 ffprobe 内容探测决定，
     *               旧实现的「扩展名分派 + 未知格式直接 null」门槛取消——ffprobe 能力内格式皆可出时长）
     * @param data 对象全量字节（enrich 现有 ByteReader 缝，存储访问路径不变）
     * @return 整秒；null=解析不出（禁猜；ffprobe 不可用/超时/失败同口径降级）
     */
    public static Integer parseSeconds(String format, byte[] data) {
        if (data == null || data.length == 0) {
            return null;
        }
        Path temp = null;
        try {
            temp = Files.createTempFile("music-duration-", suffixOf(format));
            Files.write(temp, data);
            String output = runFfprobe(temp);
            return output == null ? null : durationSeconds(output);
        } catch (java.io.IOException degraded) {
            // ffprobe 不可用/临时文件失败 → 诚实降级（与旧实现「解析不出返回 null」同语义）
            return null;
        } finally {
            if (temp != null) {
                try {
                    Files.deleteIfExists(temp);
                } catch (java.io.IOException ignored) {
                    // 临时文件清理失败不影响结果（系统临时目录自会回收）
                }
            }
        }
    }

    /** 扩展名提示：format 消毒后仅作 ffprobe 输入后缀（路径注入/异常形态一律回退 .tmp）。 */
    private static String suffixOf(String format) {
        if (format == null) {
            return ".tmp";
        }
        String f = format.toLowerCase(Locale.ROOT).trim();
        if (f.isEmpty() || f.length() > 8 || !f.chars().allMatch(ch -> Character.isLetterOrDigit(ch))) {
            return ".tmp";
        }
        return "." + f;
    }

    /** ffprobe 进程调用（media MediaProbeService 模式：ProcessBuilder + 读尽输出 + 超时）；任何失败 → null。 */
    private static String runFfprobe(Path file) {
        try {
            Process process = new ProcessBuilder(ffprobePath,
                    "-v", "error",
                    "-print_format", "json",
                    "-show_entries", "format=duration",
                    file.toAbsolutePath().toString())
                    .redirectErrorStream(true).start();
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
                return null; // 超时 → 诚实降级
            }
            if (process.exitValue() != 0) {
                return null; // ffprobe 探测失败（格式不支持/文件损坏等）→ 诚实降级
            }
            return sink.toString();
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            return null;
        } catch (java.io.IOException unavailable) {
            return null; // ffprobe 二进制缺失 → 诚实降级
        }
    }

    /** ffprobe JSON → 整秒（向下取整）；format.duration 缺失/非法 → null（禁猜）。 */
    private static Integer durationSeconds(String json) {
        try {
            JsonNode duration = JSON.readTree(json).path("format").path("duration");
            if (duration.isNumber()) {
                return truncateSeconds(duration.asDouble());
            }
            if (duration.isTextual()) {
                return truncateSeconds(Double.parseDouble(duration.asText().trim()));
            }
            return null;
        } catch (java.io.IOException | NumberFormatException invalid) {
            return null;
        }
    }

    private static Integer truncateSeconds(double seconds) {
        if (!Double.isFinite(seconds) || seconds < 0) {
            return null;
        }
        return (int) Math.min(seconds, (double) Integer.MAX_VALUE);
    }
}