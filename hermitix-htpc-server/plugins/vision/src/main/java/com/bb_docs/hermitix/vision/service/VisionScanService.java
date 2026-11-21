package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.Photo;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.io.InputStream;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

/**
 * 照片库扫描（VI-1）：S3 前缀下图片文件入库，EXIF（DateTimeOriginal/宽高）解析，
 * 失败回退（taken_at=null → 时间线按 created_at；宽高空）。幂等：object_key 分块判重 +
 * 批量 INSERT + COALESCE 补齐（模式同 music）。
 */
public final class VisionScanService {

    private static final Logger LOG = LoggerFactory.getLogger(VisionScanService.class);

    public static final int DEFAULT_LIMIT = 2000;
    private static final int CHUNK = 500;
    private static final List<String> IMAGE_EXT = List.of(
            "jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "tiff");

    /** 对象列举缝：生产由 VisionStorage.listKeys 提供；测试用内存替身。 */
    public interface KeyLister {
        List<S3Object> list(String prefix, int limit);
    }

    /** 图片内容缝：生产由 S3 GetObject 提供；测试用内存替身（喂合成 EXIF/普通字节）。 */
    public interface ContentReader {
        InputStream read(String key);
    }

    public record Result(String prefix, int objects, int added, int refreshed, int skipped) {
    }

    private final VisionConfig cfg;
    private final DataAccess data;
    private final KeyLister lister;
    private final ContentReader reader;
    /** 对象写入缝（VI-10 缩略图用）；null=不生成缩略图（既有测试路径） */
    private final VisionThumbService.ContentWriter writer;

    public VisionScanService(VisionConfig cfg, DataAccess data, VisionStorage storage) {
        this(cfg, data, storage::listKeys, storage::readContent, storage::put);
    }

    public VisionScanService(VisionConfig cfg, DataAccess data, KeyLister lister, ContentReader reader) {
        this(cfg, data, lister, reader, null);
    }

    public VisionScanService(VisionConfig cfg, DataAccess data, KeyLister lister, ContentReader reader,
                             VisionThumbService.ContentWriter writer) {
        this.cfg = cfg;
        this.data = data;
        this.lister = lister;
        this.reader = reader;
        this.writer = writer;
    }

    public Result scan(String prefix, String userId) {
        String effectivePrefix = (prefix == null || prefix.isBlank()) ? cfg.visionPrefix() : prefix;
        int max = cfg.scanMaxObjects() > 0 ? cfg.scanMaxObjects() : DEFAULT_LIMIT;

        List<S3Object> objects = lister.list(effectivePrefix, max);
        List<S3Object> images = new ArrayList<>();
        for (S3Object o : objects) {
            if (isImage(o.key())) {
                images.add(o);
            }
        }

        // 1. 分块判重
        Map<String, Photo> existing = new HashMap<>();
        PhotoMapper photos = data.mapper(PhotoMapper.class);
        String galleryId = resolveDefaultGalleryId(userId);
        for (int from = 0; from < images.size(); from += CHUNK) {
            List<String> keys = new ArrayList<>();
            for (S3Object o : images.subList(from, Math.min(from + CHUNK, images.size()))) {
                keys.add(o.key());
            }
            for (Photo row : photos.findByKeys(keys)) {
                existing.put(row.getObjectKey(), row);
            }
        }

        // 2. 分拣：新照片（含 EXIF 解析）vs 缺字段刷新
        List<Photo> inserts = new ArrayList<>();
        List<Photo> refreshes = new ArrayList<>();
        for (S3Object o : images) {
            String key = o.key();
            Photo row = existing.get(key);
            if (row == null) {
                Photo p = new Photo();
                p.setId(UUID.randomUUID().toString());
                p.setUserId(userId == null || userId.isBlank() ? "local" : userId);
                p.setObjectKey(key);
                p.setGalleryId(galleryId);
                p.setFileSize(o.size());
                try (InputStream in = reader.read(key)) {
                    // v2：流式 sha256 全量哈希（EXIF 读完后排干剩余字节）——外部移动文件后按哈希判定「移动」保关联
                    java.security.MessageDigest digest = java.security.MessageDigest.getInstance("SHA-256");
                    java.security.DigestInputStream din = new java.security.DigestInputStream(in, digest);
                    ExifMeta.Meta meta = ExifMeta.read(din, key);
                    byte[] drainBuf = new byte[8192];
                    while (din.read(drainBuf) != -1) {
                        // 排干
                    }
                    p.setContentHash(java.util.HexFormat.of().formatHex(digest.digest()));
                    p.setWidth(meta.width());
                    p.setHeight(meta.height());
                    p.setTakenAt(meta.takenAt() != null ? meta.takenAt()
                            : (o.lastModified() != null
                                    ? LocalDateTime.ofInstant(o.lastModified(), java.time.ZoneId.systemDefault())
                                    : null));
                    p.setFormat(meta.format());
                } catch (Exception readFailure) {
                    LOG.warn("照片读取失败（按无 EXIF 入库）: {} -> {}", key, String.valueOf(readFailure.getMessage()));
                    p.setFormat(ExifMeta.read(new java.io.ByteArrayInputStream(new byte[0]), key).format());
                }
                p.setCreatedAt(LocalDateTime.now());
                inserts.add(p);
            } else if (row.getWidth() == null || row.getTakenAt() == null) {
                // 仅有可补字段时才刷新：本次也解析不出（无 EXIF 内容）则跳过，保证重复扫描幂等
                ExifMeta.Meta meta = null;
                try (InputStream in = reader.read(key)) {
                    meta = ExifMeta.read(in, key);
                } catch (Exception readFailure) {
                    LOG.warn("照片刷新读取失败: {} -> {}", key, String.valueOf(readFailure.getMessage()));
                }
                boolean canFillWidth = meta != null && meta.width() != null;
                boolean canFillTaken = meta != null && meta.takenAt() != null;
                if (canFillWidth || canFillTaken) {
                    Photo patch = new Photo();
                    patch.setObjectKey(key);
                    patch.setWidth(canFillWidth ? meta.width() : null);
                    patch.setHeight(canFillWidth ? meta.height() : null);
                    patch.setTakenAt(canFillTaken ? meta.takenAt() : null);
                    refreshes.add(patch);
                }
            }
        }

        if (!inserts.isEmpty()) {
            photos.insertBatch(inserts);
            // VI-10：新照片生成 ≤512px 缩略图（writer 未装配时跳过；失败仅告警不影响扫描结果）
            if (writer != null) {
                for (Photo p : inserts) {
                    VisionThumbService.generate(p.getObjectKey(), reader::read, writer).ifPresent(
                            key -> photos.setThumbKey(p.getId(), key));
                }
            }
        }
        for (Photo patch : refreshes) {
            photos.refresh(patch);
        }

        int skipped = objects.size() - images.size();
        Result r = new Result(effectivePrefix, objects.size(), inserts.size(), refreshes.size(), skipped);
        LOG.info("照片库扫描完成 prefix={} 对象={} 图片={} 新增={} 刷新={} 跳过={}",
                effectivePrefix, objects.size(), images.size(), inserts.size(), refreshes.size(), skipped);
        return r;
    }

    private boolean isImage(String key) {
        int dot = key.lastIndexOf('.');
        if (dot < 0 || dot == key.length() - 1) {
            return false;
        }
        String ext = key.substring(dot + 1).toLowerCase(Locale.ROOT);
        return IMAGE_EXT.contains(ext);
    }

    /** 用户默认图库（无则创建，prefix=存储根）；扫描入库一律挂当前用户默认图库（v2） */
    private String resolveDefaultGalleryId(String userId) {
        GalleryMapper gm = data.mapper(GalleryMapper.class);
        Gallery found = gm.findDefault(userId);
        if (found != null) {
            return found.getId();
        }
        Gallery created = new Gallery();
        created.setId(UUID.randomUUID().toString());
        created.setOwnerId(userId);
        created.setName("默认图库");
        created.setPrefix(cfg.visionPrefix());
        created.setCreatedAt(LocalDateTime.now());
        gm.insert(created);
        gm.insertMember(created.getId(), userId, "owner");
        return created.getId();
    }
}
