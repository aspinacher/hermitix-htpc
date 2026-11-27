package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.config.AppConfig;
import com.bb_docs.hermitix.media.db.MyBatisFactory;
import com.bb_docs.hermitix.media.db.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * 媒体库扫描：把对象存储前缀下的视频文件登记进 media_item。
 *
 * <p>批量模式（容量压测结论）：先分块 IN 查询判重，再在**一个 BATCH 会话**里
 * 完成全部插入与刷新——逐行 tx 会产生 2N 次 SQL 往返（1 万条 47s），
 * 批量后仅 ~2N/500 次（预期秒级）。
 */
public final class MediaScanService {

    private static final Logger log = LoggerFactory.getLogger(MediaScanService.class);

    /** 单次扫描最多处理的对象数，防止超大桶拖垮请求线程 */
    public static final int DEFAULT_LIMIT = 2000;

    /** 判重 / 批量写的分块大小 */
    private static final int CHUNK = 500;

    private final AppConfig cfg;
    private final MyBatisFactory db;
    private final StorageService storage;

    public MediaScanService(AppConfig cfg, MyBatisFactory db, StorageService storage) {
        this.cfg = cfg;
        this.db = db;
        this.storage = storage;
    }

    /**
     * 扫描并入库。
     *
     * @param libraryId 媒体库 id（登记到该库）
     * @param prefix    对象键前缀；为空则回落到配置的 s3.video-prefix
     * @param limit     最多处理对象数，<=0 用默认值
     */
    public Result scan(String libraryId, String prefix, int limit) {
        String effectivePrefix = (prefix == null || prefix.isBlank()) ? cfg.s3VideoPrefix() : prefix;
        int max = limit > 0 ? limit : DEFAULT_LIMIT;

        List<S3Object> objects = storage.listKeys(effectivePrefix, max);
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
            List<MediaItem> rows = db.query(s -> s.getMapper(MediaItemMapper.class).findByKeys(keys));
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

        // 3. 单个 BATCH 会话完成全部写入（一次网络往返提交）
        if (!inserts.isEmpty() || !refreshes.isEmpty()) {
            List<MediaItem> finalInserts = inserts;
            List<MediaItem> finalRefreshes = refreshes;
            db.batch(s -> {
                MediaItemMapper mapper = s.getMapper(MediaItemMapper.class);
                for (MediaItem item : finalInserts) {
                    mapper.insert(item);
                }
                for (MediaItem patch : finalRefreshes) {
                    mapper.refresh(patch);
                }
            });
        }

        int added = inserts.size();
        int refreshed = refreshes.size();
        int skipped = objects.size() - videos.size();
        Result r = new Result(effectivePrefix, objects.size(), added, refreshed, skipped);
        log.info("库扫描完成 library={} prefix={} 对象={} 新增={} 刷新={} 跳过={} 耗时见访问日志",
                libraryId, effectivePrefix, objects.size(), added, refreshed, skipped);
        return r;
    }

    /** 扫描结果 */
    public record Result(String prefix, int scanned, int added, int refreshed, int skipped) {
    }
}