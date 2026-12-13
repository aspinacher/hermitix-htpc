package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaMetadataMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaMetadata;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.UUID;

/**
 * V9 本地海报抽取（第 191 轮·视觉打磨收尾）：首次请求时 ffmpeg 抽帧上传 S3，键缓存 media_metadata.poster_key。
 * <ul>
 *   <li>输入用 S3 预签名内链（ffmpeg 直读，镜像 MediaTranscodeService 模式）；</li>
 *   <li>输出 320px 宽 JPEG，落 posters/{itemId}.jpg；</li>
 *   <li>任一步失败返回 null（前端保留占位，禁假图）；条母不存在/已删除同样 null。</li>
 * </ul>
 */
public final class PosterService {

    private static final Logger LOG = LoggerFactory.getLogger(PosterService.class);

    private final DataAccess data;
    private final MediaPluginConfig cfg;
    private final MediaStorage storage;

    public PosterService(DataAccess data, MediaPluginConfig cfg, MediaStorage storage) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
    }

    /** 海报获取结果：found(url)/missing(条目不存在)/failed(抽取或素材失败)。 */
    public record Result(String url, boolean missing) {
        public static Result found(String url) { return new Result(url, false); }
        public static Result notFound() { return new Result(null, true); }
        public static Result failure() { return new Result(null, false); }
    }
    /** 取海报预签名 URL；无缓存则抽帧（失败返回 null）。 */
    public Result poster(String itemId) {
        if (itemId == null || itemId.isEmpty()) {
            return Result.notFound();
        }
        MediaMetadata cached = data.mapper(MediaMetadataMapper.class).findByItemId(itemId);
        if (cached != null && cached.getPosterKey() != null && !cached.getPosterKey().isEmpty()) {
            return Result.found(storage.presignGet(cached.getPosterKey(), cfg.s3PresignTtl()));
        }
        MediaItem item = data.mapper(MediaItemMapper.class).findById(itemId);
        if (item == null || item.getObjectKey() == null) {
            return Result.notFound();
        }
        String key = extract(item);
        if (key == null) {
            return Result.failure();
        }
        try {
            if (cached == null) {
                MediaMetadata meta = new MediaMetadata();
                meta.setItemId(itemId);
                meta.setPosterKey(key);
                meta.setUpdatedAt(java.time.LocalDateTime.now());
                data.mapper(MediaMetadataMapper.class).insert(meta);
            } else {
                data.mapper(MediaMetadataMapper.class).updatePosterKey(itemId, key);
            }
        } catch (Exception cacheFailure) {
            LOG.warn("海报键缓存失败 item={} err={}", itemId, cacheFailure.toString());
        }
        return Result.found(storage.presignGet(key, cfg.s3PresignTtl()));
    }

    /** 流式出字节用：读缓存的 poster_key（无则 null——ffmpeg 未出图时 503）。 */
    public String posterKeyOf(String itemId) {
        try {
            MediaMetadata meta = data.mapper(MediaMetadataMapper.class).findByItemId(itemId);
            return meta == null ? null : meta.getPosterKey();
        } catch (Exception failure) {
            return null;
        }
    }

    /** ffmpeg 抽帧→上传；失败返回 null（含降级路径）。 */
    private String extract(MediaItem item) {
        Path tmp = null;
        try {
            String inputUrl = storage.presignGetInternal(item.getObjectKey(), cfg.s3PresignTtl());
            Path dir = Files.createTempDirectory("hermitix-poster-");
            tmp = dir.resolve("poster.jpg");
            List<String> cmd = List.of(
                    cfg.ffmpegPath(), "-y", "-ss", "1", "-i", inputUrl,
                    "-frames:v", "1", "-vf", "scale=320:-2", tmp.toString());
            LOG.info("海报抽取开始 item={} cmd={}", item.getId(), String.join(" ", cmd));
            Process process = new ProcessBuilder(cmd).redirectErrorStream(true).start();
            try (BufferedReader reader = new BufferedReader(new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = reader.readLine()) != null) {
                    LOG.debug("ffmpeg-poster[{}] {}", item.getId(), line);
                }
            }
            int code = process.waitFor();
            if (code != 0 || !Files.exists(tmp) || Files.size(tmp) == 0) {
                LOG.warn("海报抽取失败 item={} code={}", item.getId(), code);
                return null;
            }
            String key = "posters/" + item.getId() + ".jpg";
            storage.upload(key, tmp, Files.size(tmp));
            return key;
        } catch (Exception failure) {
            LOG.warn("海报抽取异常 item={} err={}", item.getId(), failure.toString());
            return null;
        } finally {
            if (tmp != null) {
                try {
                    Files.deleteIfExists(tmp);
                } catch (Exception ignore) {
                    // 临时文件清理失败不影响主流程
                }
            }
        }
    }
}