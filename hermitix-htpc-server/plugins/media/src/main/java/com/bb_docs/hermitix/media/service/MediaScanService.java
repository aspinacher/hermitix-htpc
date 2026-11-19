package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * 媒体库扫描：把对象存储前缀下的视频文件登记进 media_item。
 *
 * <p>批量模式（容量压测结论）：先分块 IN 查询判重，再以单语句多值 INSERT 批量写、
 * 逐条 refresh 补齐——DataAccess SPI 为「单次调用一会话」无会话透传，
 * 单语句多值 INSERT 同样把 2N 次 SQL 往返压到 ~N/CHUNK + 刷新条数。
 * <p>幂等：按 object_key 判重，已存在且信息齐全的条目不动（重复扫描 added/refreshed 归零）。
 */
public final class MediaScanService {

    private static final Logger log = LoggerFactory.getLogger(MediaScanService.class);

    /** 单次扫描最多处理的对象数，防止超大桶拖垮请求线程 */
    public static final int DEFAULT_LIMIT = 2000;

    /** 判重 / 批量写的分块大小 */
    private static final int CHUNK = 500;

    private final MediaPluginConfig cfg;
    private final DataAccess data;
    private final KeyLister lister;

    /** 对象列举缝：生产由 StorageService.listKeys 提供；测试用内存替身驱动（不连 S3）。 */
    public interface KeyLister {
        List<S3Object> list(String prefix, int limit);
    }

    public MediaScanService(MediaPluginConfig cfg, DataAccess data, StorageService storage) {
        this(cfg, data, storage::listKeys);
    }

    public MediaScanService(MediaPluginConfig cfg, DataAccess data, KeyLister lister) {
        this.cfg = cfg;
        this.data = data;
        this.lister = lister;
    }

    /**
     * 扫描并入库。
     *
     * @param libraryId 媒体库 id（登记到该库）
     * @param prefix    对象键前缀；为空则回落到配置的 s3.video-prefix
     * @param limit     最多处理对象数，<=0 用默认值
     * @param userId    归属用户（鉴权开启时为 Principal.userId()，否则 'local'）
     */
    public Result scan(String libraryId, String prefix, int limit, String userId) {
        String effectivePrefix = (prefix == null || prefix.isBlank()) ? cfg.s3VideoPrefix() : prefix;
        int max = limit > 0 ? limit : DEFAULT_LIMIT;

        List<S3Object> objects = lister.list(effectivePrefix, max);
        List<S3Object> videos = new ArrayList<>();
        for (S3Object o : objects) {
            if (MediaKey.isVideo(o.key())) {
                videos.add(o);
            }
        }

        // 1. 分块 IN 查询已存在行（只取判重与刷新所需字段）
        Map<String, MediaItem> existing = new HashMap<>();
        for (int from = 0; from < videos.size(); from += CHUNK) {
            List<String> keys = new ArrayList<>();
            for (S3Object o : videos.subList(from, Math.min(from + CHUNK, videos.size()))) {
                keys.add(o.key());
            }
            List<MediaItem> rows = data.mapper(MediaItemMapper.class).findByKeys(keys);
            for (MediaItem row : rows) {
                existing.put(row.getObjectKey(), row);
            }
        }

        // 2. 分拣：新条目 vs 需要刷新的条目
        List<MediaItem> inserts = new ArrayList<>();
        List<MediaItem> refreshes = new ArrayList<>();
        for (S3Object o : videos) {
            String key = o.key();
            MediaItem row = existing.get(key);
            if (row == null) {
                MediaItem item = new MediaItem();
                item.setId(UUID.randomUUID().toString());
                item.setUserId(userId == null || userId.isBlank() ? "local" : userId);
                item.setLibraryId(libraryId);
                item.setObjectKey(key);
                item.setFileSize(o.size());
                item.setTitleRaw(MediaKey.stem(key));
                item.setCreatedAt(LocalDateTime.now());
                inserts.add(item);
            } else {
                boolean sizeChanged = row.getFileSize() == null || !row.getFileSize().equals(o.size());
                boolean titleMissing = row.getTitleRaw() == null || row.getTitleRaw().isBlank();
                if (sizeChanged || titleMissing) {
                    MediaItem patch = new MediaItem();
                    patch.setObjectKey(key);
                    patch.setFileSize(o.size());
                    patch.setTitleRaw(titleMissing ? MediaKey.stem(key) : null);
                    refreshes.add(patch);
                }
            }
        }

        // 3. 批量写：单语句多值 INSERT；刷新逐条（COALESCE 语义需逐行参数）
        if (!inserts.isEmpty()) {
            data.mapper(MediaItemMapper.class).insertBatch(inserts);
        }
        MediaItemMapper mapper = data.mapper(MediaItemMapper.class);
        for (MediaItem patch : refreshes) {
            mapper.refresh(patch);
        }

        int added = inserts.size();
        int refreshed = refreshes.size();
        int skipped = objects.size() - videos.size();
        Result r = new Result(effectivePrefix, objects.size(), added, refreshed, skipped);
        log.info("库扫描完成 library={} prefix={} 对象={} 新增={} 刷新={} 跳过={}",
                libraryId, effectivePrefix, objects.size(), added, refreshed, skipped);
        return r;
    }

    /** 扫描结果 */
    public record Result(String prefix, int scanned, int added, int refreshed, int skipped) {
    }
}
