package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.vision.mapper.CategoryMapper;
import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Category;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.Photo;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.io.InputStream;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * 照片库扫描（VI-1，v2.1 图库作用域重写，docs/04 4 节）：
 * - 扫描范围=图库父文件夹（prefix），入库照片归属该图库；
 * - 子目录自动建分类（分类名=目录名，物理联动）；
 * - 外部移动检测：消失 key 与新 key 按 content_hash 匹配，判定为移动（UPDATE key，保 id/批注/标签/缩略图）；
 * - content_hash 回填（老照片 NULL 时补算，流式 sha256 排干全量）；
 * - 派生对象不入库（*.thumb.jpg 服务端缩略图 / *.preview.jpg 客户端登记预览，VC-17 链路）；
 *   真删除文件则删行+关联（预览对象若曾误入库，下一次扫描按消失行自愈清除）。
 * 幂等：object_key 判重 + 批量 INSERT + COALESCE 补齐。
 */
public final class VisionScanService {

    private static final Logger LOG = LoggerFactory.getLogger(VisionScanService.class);

    public static final int DEFAULT_LIMIT = 2000;
    private static final int CHUNK = 500;
    // VIS-15 格式链路：与 VisionUploadService 上传白名单对齐（11 种）——
    // heif 此前仅上传侧收录，库内 .heif 文件被扫描跳过而上传却接受（同容器家族两入口不一致）。
    // avif/jxl 随 VIS-15 裁决（2026-12-16）两入口同步收录：store-only 入库（无 thumb——
    // VisionThumbService 对二者返回 empty，与 HEIC 先例同链路；客户端经 thumb-source 登记预览）。
    private static final List<String> IMAGE_EXT = List.of(
            "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "tiff", "avif", "jxl");

    /** 对象列举缝：生产由 VisionStorage.listKeys 提供；测试用内存替身。 */
    public interface KeyLister {
        List<S3Object> list(String prefix, int limit);
    }

    /** 图片内容缝：生产由 S3 GetObject 提供；测试用内存替身（喂合成 EXIF/普通字节）。 */
    public interface ContentReader {
        InputStream read(String key);
    }

    public record Result(String prefix, int objects, int added, int refreshed, int skipped,
                         int moved, int removed) {
    }

    private final VisionConfig cfg;
    private final com.bb_docs.hermitix.server.api.spi.DataAccess data;
    private final KeyLister lister;
    private final ContentReader reader;
    /** 对象写入缝（VI-10 缩略图用）；null=不生成缩略图（既有测试路径） */
    private final VisionThumbService.ContentWriter writer;

    public VisionScanService(VisionConfig cfg, com.bb_docs.hermitix.server.api.spi.DataAccess data, VisionStorage storage) {
        this(cfg, data, storage::listKeys, storage::readContent, storage::put);
    }

    public VisionScanService(VisionConfig cfg, com.bb_docs.hermitix.server.api.spi.DataAccess data, KeyLister lister, ContentReader reader) {
        this(cfg, data, lister, reader, null);
    }

    public VisionScanService(VisionConfig cfg, com.bb_docs.hermitix.server.api.spi.DataAccess data, KeyLister lister, ContentReader reader,
                             VisionThumbService.ContentWriter writer) {
        this.cfg = cfg;
        this.data = data;
        this.lister = lister;
        this.reader = reader;
        this.writer = writer;
    }

    /** 图库作用域扫描（v2.1）：galleryId 缺省回退用户默认图库 */
    public Result scan(String galleryId, String userId) {
        GalleryMapper gm = data.mapper(GalleryMapper.class);
        CategoryMapper cats = data.mapper(CategoryMapper.class);
        Gallery gallery = (galleryId != null && !galleryId.isBlank())
                ? gm.findById(galleryId)
                : resolveDefaultGallery(userId);
        if (gallery == null) {
            throw new IllegalArgumentException("图库不存在: " + galleryId);
        }
        String effectivePrefix = gallery.getPrefix();
        String gid = gallery.getId();
        int max = cfg.scanMaxObjects() > 0 ? cfg.scanMaxObjects() : DEFAULT_LIMIT;

        List<S3Object> objects = lister.list(effectivePrefix, max);
        List<S3Object> images = new ArrayList<>();
        for (S3Object o : objects) {
            if (isImage(o.key()) && !isDerived(o.key())) {
                images.add(o);
            }
        }

        PhotoMapper photos = data.mapper(PhotoMapper.class);

        // 1. 图库内现有行 + 列举 key 集
        List<Photo> rows = photos.findByGallery(gid);
        Map<String, Photo> byKey = new HashMap<>();
        for (Photo r : rows) {
            byKey.put(r.getObjectKey(), r);
        }
        Set<String> listedKeys = new HashSet<>();
        for (S3Object o : images) {
            listedKeys.add(o.key());
        }

        // 2. 分拣：新照片（含哈希+EXIF）/ 既有刷新（含哈希回填）
        List<Photo> inserts = new ArrayList<>();
        List<Photo> refreshes = new ArrayList<>();
        Map<String, String> catIdByDir = new HashMap<>();
        for (S3Object o : images) {
            String key = o.key();
            Photo row = byKey.get(key);
            if (row == null) {
                Photo p = new Photo();
                p.setId(UUID.randomUUID().toString());
                p.setUserId(userId == null || userId.isBlank() ? "local" : userId);
                p.setGalleryId(gid);
                p.setObjectKey(key);
                p.setFileSize(o.size());
                ReadResult rr = readWithHash(key);
                if (rr.meta() != null) {
                    p.setWidth(rr.meta().width());
                    p.setHeight(rr.meta().height());
                    p.setTakenAt(rr.meta().takenAt() != null ? rr.meta().takenAt()
                            : (o.lastModified() != null
                                    ? LocalDateTime.ofInstant(o.lastModified(), java.time.ZoneId.systemDefault())
                                    : null));
                    p.setFormat(rr.meta().format());
                } else {
                    LOG.warn("照片读取失败（按无 EXIF 入库）: {}", key);
                    try {
                        p.setFormat(ExifMeta.read(new java.io.ByteArrayInputStream(new byte[0]), key).format());
                    } catch (Exception ignored) {
                        p.setFormat(null);
                    }
                }
                p.setContentHash(rr.hash());
                p.setCreatedAt(LocalDateTime.now());
                // 子目录自动建分类（分类名=目录名；物理联动，前缀即归属）
                String dir = dirOf(key, effectivePrefix);
                if (dir != null) {
                    catIdByDir.computeIfAbsent(dir, d -> findOrCreateCategory(cats, gid, p.getUserId(), d));
                }
                inserts.add(p);
            } else if (row.getWidth() == null || row.getTakenAt() == null || row.getContentHash() == null
                    || (row.getThumbKey() == null && writer != null)) {
                // 仅有可补字段/哈希时才刷新：本次也解析不出则跳过，保证重复扫描幂等
                ReadResult rr = readWithHash(key);
                boolean canFillWidth = rr.meta() != null && rr.meta().width() != null;
                boolean canFillTaken = rr.meta() != null && rr.meta().takenAt() != null;
                boolean canFillHash = row.getContentHash() == null && rr.hash() != null;
                if (canFillWidth || canFillTaken) {
                    Photo patch = new Photo();
                    patch.setObjectKey(key);
                    patch.setWidth(canFillWidth ? rr.meta().width() : null);
                    patch.setHeight(canFillWidth ? rr.meta().height() : null);
                    patch.setTakenAt(canFillTaken ? rr.meta().takenAt() : null);
                    refreshes.add(patch);
                }
                if (canFillHash) {
                    photos.setHash(row.getId(), rr.hash());
                }
                // v2：缩略图回填（TwelveMonkeys 扩展解码覆盖后，老照片补 thumb_key）
                if (row.getThumbKey() == null && writer != null) {
                    VisionThumbService.generate(key, reader::read, writer).ifPresent(
                            tk -> photos.setThumbKey(row.getId(), tk));
                }
            }
        }

        // 3. 移动检测：消失 key 与新 key 按 content_hash 匹配，判定为移动（UPDATE key，保 id/关联）
        Map<String, Photo> disappeared = new HashMap<>();
        for (Photo r : rows) {
            if (!listedKeys.contains(r.getObjectKey())) {
                disappeared.put(r.getObjectKey(), r);
            }
        }
        Map<String, Photo> byHash = new HashMap<>();
        for (Photo d : disappeared.values()) {
            if (d.getContentHash() != null) {
                byHash.put(d.getContentHash(), d);
            }
        }
        int moved = 0;
        List<Photo> realInserts = new ArrayList<>();
        for (Photo p : inserts) {
            Photo match = p.getContentHash() != null ? byHash.remove(p.getContentHash()) : null;
            if (match != null) {
                // 移动：新 key 回写（保留 id/批注/标签；缩略图对象不动，thumb_key 仍指向可访问对象）
                photos.updateKey(match.getId(), p.getObjectKey(), match.getThumbKey());
                disappeared.remove(match.getObjectKey());
                moved++;
            } else {
                realInserts.add(p);
            }
        }

        // 4. 真删除：未匹配的消失行，删行+关联
        int removed = 0;
        for (Photo d : disappeared.values()) {
            photos.deleteAnnotationsByPhoto(d.getId());
            photos.deletePhotoLinksByPhoto(d.getId());
            photos.deletePhotoTagLinksByPhoto(d.getId());
            photos.deleteRow(d.getId());
            removed++;
            if (removed <= 10) {
                LOG.info("扫描删除失效行（文件已不存在）: {}", d.getObjectKey());
            }
        }

        // 5. 批量入库 + 缩略图 + 刷新
        if (!realInserts.isEmpty()) {
            photos.insertBatch(realInserts);
            // 自审：链接新照片到目录分类（catIdByDir 此前只建分类不插链接——自动分类全是空壳，筛选不命中）
            for (Photo p : realInserts) {
                String pdir = dirOf(p.getObjectKey(), effectivePrefix);
                if (pdir != null) {
                    String cid = catIdByDir.computeIfAbsent(pdir, d -> findOrCreateCategory(cats, gid, p.getUserId(), d));
                    cats.insertPhotoLink(java.util.UUID.randomUUID().toString(), cid, p.getId());
                    LOG.info("扫描自动归分类: {} -> {}", p.getObjectKey(), pdir);
                }
            }
            if (writer != null) {
                for (Photo p : realInserts) {
                    VisionThumbService.generate(p.getObjectKey(), reader::read, writer).ifPresent(
                            key -> photos.setThumbKey(p.getId(), key));
                }
            }
        }
        for (Photo patch : refreshes) {
            photos.refresh(patch);
        }

        int skipped = objects.size() - images.size();
        Result r = new Result(effectivePrefix, objects.size(), realInserts.size(), refreshes.size(), skipped, moved, removed);
        LOG.info("照片库扫描完成 gallery={} prefix={} 对象={} 图片={} 新增={} 刷新={} 移动={} 删除={} 跳过={}",
                gallery.getName(), effectivePrefix, objects.size(), images.size(), realInserts.size(),
                refreshes.size(), moved, removed, skipped);
        return r;
    }

    private record ReadResult(ExifMeta.Meta meta, String hash) {
    }

    /** 单遍读取：EXIF 解析 + 全量 sha256（DigestInputStream + 排干） */
    private ReadResult readWithHash(String key) {
        try (InputStream in = reader.read(key)) {
            java.security.MessageDigest digest = java.security.MessageDigest.getInstance("SHA-256");
            java.security.DigestInputStream din = new java.security.DigestInputStream(in, digest);
            ExifMeta.Meta meta = ExifMeta.read(din, key);
            byte[] drainBuf = new byte[8192];
            while (din.read(drainBuf) != -1) {
                // 排干剩余字节保证全量哈希
            }
            return new ReadResult(meta, java.util.HexFormat.of().formatHex(digest.digest()));
        } catch (Exception failure) {
            LOG.warn("内容读取失败: {} -> {}", key, String.valueOf(failure.getMessage()));
            return new ReadResult(null, null);
        }
    }

    /** object_key 相对图库前缀的首段目录名；无子目录（直接在父文件夹）返回 null = 未分类 */
    private static String dirOf(String key, String galleryPrefix) {
        if (!key.startsWith(galleryPrefix)) {
            return null;
        }
        String rel = key.substring(galleryPrefix.length());
        int slash = rel.indexOf('/');
        if (slash <= 0) {
            return null;
        }
        return rel.substring(0, slash);
    }

    /** 图库内按名找分类，无则建（物理联动：目录本就存在，无需建目录） */
    private String findOrCreateCategory(CategoryMapper cats, String galleryId, String userId, String dir) {
        Category found = cats.findByName(galleryId, dir);
        if (found != null) {
            return found.getId();
        }
        Category c = new Category();
        c.setId(UUID.randomUUID().toString());
        c.setGalleryId(galleryId);
        c.setUserId(userId == null || userId.isBlank() ? "local" : userId);
        c.setName(dir);
        c.setCreatedAt(LocalDateTime.now());
        cats.insert(c);
        LOG.info("扫描自动建分类: {}", dir);
        return c.getId();
    }

    /** 用户默认图库（无则创建，prefix=存储根） */
    private Gallery resolveDefaultGallery(String userId) {
        GalleryMapper gm = data.mapper(GalleryMapper.class);
        Gallery found = gm.findDefault(userId);
        if (found != null) {
            return found;
        }
        Gallery created = new Gallery();
        created.setId(UUID.randomUUID().toString());
        created.setOwnerId(userId);
        created.setName("默认图库");
        created.setPrefix(cfg.visionPrefix());
        created.setCreatedAt(LocalDateTime.now());
        gm.insert(created);
        gm.insertMember(created.getId(), userId, "owner");
        return created;
    }

    private boolean isImage(String key) {
        int dot = key.lastIndexOf('.');
        if (dot < 0 || dot == key.length() - 1) {
            return false;
        }
        String ext = key.substring(dot + 1).toLowerCase(Locale.ROOT);
        return IMAGE_EXT.contains(ext);
    }

    /** 派生对象判定：服务端缩略图（*.thumb.jpg）与客户端登记预览（*.preview.jpg，VC-17 HEIC 预览链）——
     *  均非原图，扫描不得作为独立照片入库（防幻影照片：预览 JPEG 与原图内容哈希不同，不会被去重拦截）。 */
    private static boolean isDerived(String key) {
        return key.endsWith(".thumb.jpg") || key.endsWith(".preview.jpg");
    }
}
