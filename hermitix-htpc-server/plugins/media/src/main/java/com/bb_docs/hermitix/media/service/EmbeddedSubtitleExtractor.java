package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.MediaSubtitleMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaSubtitle;
import com.bb_docs.hermitix.server.api.http.BodyReads;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.TimeUnit;

/**
 * MED-13 内嵌软字幕提取（ffmpeg）：把容器内嵌文本字幕轨提取为 .srt/.vtt 并登记 media_subtitle（embedded=true）。
 *
 * <p>可行性调研结论：ffmpeg 可直读 S3 内网预签名直链（与转码/探测同源，无本地下载），
 * {@code -map 0:s:<n>} 选字幕轨，输出走 stdout（{@code -f srt|webvtt -}）——无临时文件、不触 C 盘临时目录硬规则。
 * 图形字幕（PGS/VobSub 等）无文本表示 → ffmpeg 显式失败 → 本类显式报错（禁编造）。
 *
 * <p>实测状态：**待验证** —— 单测只覆盖命令构造（纯函数）；真实提取需 dev01 的 ffmpeg + 含内嵌字幕的 mkv。
 * 不依赖本能力的替代路径：客户端用其他工具提取后走外挂上传（POST /api/media/{id}/subtitles）。
 */
public final class EmbeddedSubtitleExtractor {

    /** 提取超时（秒）：字幕轨提取为轻量转码，60s 足够；超时显式失败。 */
    private static final long EXTRACT_TIMEOUT_SECONDS = 60L;

    private final DataAccess data;
    private final MediaPluginConfig cfg;
    private final MediaStorage storage;

    public EmbeddedSubtitleExtractor(DataAccess data, MediaPluginConfig cfg, MediaStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    /**
     * ffmpeg 命令构造（纯函数，可单测）：读预签名直链 → 选字幕轨 → 输出 stdout。
     *
     * @param format srt 或 vtt（其余值按 srt 处理）
     */
    public static List<String> buildCommand(String ffmpegPath, String inputUrl, int trackIndex, String format) {
        if (trackIndex < 0) {
            throw new IllegalArgumentException("track_index 不能为负: " + trackIndex);
        }
        String muxer = SubtitleConverter.FORMAT_VTT.equals(format) ? "webvtt" : "srt";
        return List.of(ffmpegPath, "-v", "error", "-i", inputUrl,
                "-map", "0:s:" + trackIndex, "-f", muxer, "-");
    }

    /**
     * 提取并登记（embedded=true）。
     *
     * @throws IllegalStateException ffmpeg 缺失/超时/提取失败（显式错误，禁编造；细节只进服务端日志）
     */
    public MediaSubtitle extractAndRegister(MediaItem item, int trackIndex, String format) {
        String url = storage.presignGetInternal(item.getObjectKey(), cfg.s3PresignTtl());
        List<String> command = buildCommand(cfg.ffmpegPath(), url, trackIndex, format);
        byte[] bytes;
        String stderr;
        try {
            Process process = new ProcessBuilder(command).redirectErrorStream(false).start();
            bytes = BodyReads.readAllBytes(process.getInputStream());
            try (BufferedReader reader = new BufferedReader(
                    new InputStreamReader(process.getErrorStream(), StandardCharsets.UTF_8))) {
                StringBuilder sink = new StringBuilder();
                String line;
                while ((line = reader.readLine()) != null) {
                    sink.append(line).append('\n');
                }
                stderr = sink.toString();
            }
            if (!process.waitFor(EXTRACT_TIMEOUT_SECONDS, TimeUnit.SECONDS)) {
                process.destroyForcibly();
                throw new IllegalStateException("字幕提取超时（>" + EXTRACT_TIMEOUT_SECONDS + "s）");
            }
            if (process.exitValue() != 0 || bytes.length == 0) {
                throw new IllegalStateException("字幕轨提取失败（track " + trackIndex + "，可能为图形字幕）: "
                        + firstLine(stderr));
            }
        } catch (IOException error) {
            throw new IllegalStateException("ffmpeg 不可用（配置 " + cfg.ffmpegPath() + "）: " + error.getMessage(), error);
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("字幕提取被中断", error);
        }
        boolean vtt = SubtitleConverter.FORMAT_VTT.equals(format);
        String objectKey = "subtitles/" + item.getId() + "/" + UUID.randomUUID() + (vtt ? ".vtt" : ".srt");
        storage.put(objectKey, bytes, vtt ? "text/vtt" : "text/plain");
        MediaSubtitle row = new MediaSubtitle();
        row.setId(UUID.randomUUID().toString());
        row.setItemId(item.getId());
        row.setUserId(item.getUserId());
        row.setObjectKey(objectKey);
        row.setFormat(vtt ? SubtitleConverter.FORMAT_VTT : SubtitleConverter.FORMAT_SRT);
        row.setEmbedded(true);
        row.setSourceTrackIndex(trackIndex);
        data.mapper(MediaSubtitleMapper.class).insert(row);
        return row;
    }

    private static String firstLine(String text) {
        if (text == null) {
            return "";
        }
        int index = text.indexOf('\n');
        return index < 0 ? text.trim() : text.substring(0, index).trim();
    }
}