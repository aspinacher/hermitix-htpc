package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Photo;

import java.io.ByteArrayInputStream;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Locale;
import java.util.UUID;

/**
 * 图片上传入库（VI-11，用户 2026-11-21 需求「拖拽上传进 v1」）：
 * raw body 字节 → S3 photos/upload/&lt;uuid&gt;-&lt;文件名&gt; → EXIF/宽高解析 → vision_photo 入库 → 生成缩略图。
 * 校验：扩展名在 IMAGE_EXT；大小 ≤ uploadMaxBytes（默认 50MB）；文件名去路径分隔符。
 * store-only 形态（heic/heif/avif/jxl）：服务端不可解码 → 不生成缩略图；宽高仅 HEIC/HEIF 经
 * metadata-extractor HeifDirectory（ispe）零依赖回填（AVIF 走 QuickTime 路径/JXL 无 handler，不回填）；
 * 客户端预览经 thumb-source 登记（VC-17 链路，HEIC 先例）。
 */
public final class VisionUploadService {

    /**
     * 第294轮·绑定路由：相册上传目标。albumId=归属相册（入库后自动挂链，幂等）；
     * storageProfileId=相册绑定 profile（可空=全局默认，行内 storage_profile_id 记 NULL）；
     * keyPrefix=对象键目录前缀（可空=按既有规则 photos/upload/ 或分类前缀）。
     */
    public record AlbumTarget(String albumId, String storageProfileId, String keyPrefix) {
    }

    // VIS-15 裁决（2026-12-16，主会话已定）：+avif/jxl = 11 种——store-only 入库语义
    // （无服务端缩略图/宽高/转换；浏览器原生渲染 AVIF，JXL 无浏览器解码=已知限制）。
    private static final List<String> IMAGE_EXT = List.of(
            "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "tiff", "avif", "jxl");

    private final com.bb_docs.hermitix.server.api.spi.DataAccess data;
    private final PhotoMapper photos;
    private final VisionThumbService.ContentWriter writer;
    private final long maxBytes;

    public VisionUploadService(com.bb_docs.hermitix.server.api.spi.DataAccess data,
                               VisionThumbService.ContentWriter writer, long maxBytes) {
        this.data = data;
        this.photos = data.mapper(PhotoMapper.class);
        this.writer = writer;
        this.maxBytes = maxBytes;
    }

    /** 兼容旧签名（不带分类；等同传 null categoryId）。 */
    public Photo upload(String filename, byte[] body, String userId, String galleryId) {
        return upload(filename, body, userId, galleryId, null);
    }

    /**
     * categoryId 非空 = 上传即落该分类目录（photos/&lt;分类名&gt;/ 前缀，与 movePhoto 的
     * 物理+逻辑一致语义同源），并写入分类链接；分类不存在或不属于该图库抛 IllegalArgumentException。
     * 其余校验失败抛 IllegalArgumentException；存储失败抛 IllegalStateException。
     */
    public Photo upload(String filename, byte[] body, String userId, String galleryId, String categoryId) {
        return upload(filename, body, userId, galleryId, categoryId, null, null);
    }

    /**
     * 第294轮·绑定路由上传：targetWriter=按行解析的绑定存储写缝（null=构造期全局缝，既有调用不变）；
     * target=相册目标（绑定 profile 写入行 storage_profile_id；albumId 自动挂链；keyPrefix 覆盖默认目录）。
     * 校验/去重/缩略图语义同 5 参版本；幂等去重仍先于写入（同图库同内容返回既有行——既有 VC-20 语义，
     * 不随绑定目标变化，披露在案）。
     */
    public Photo upload(String filename, byte[] body, String userId, String galleryId, String categoryId,
                        VisionThumbService.ContentWriter targetWriter, AlbumTarget albumTarget) {
        if (filename == null || filename.isBlank()) {
            throw new IllegalArgumentException("缺少 filename");
        }
        String base = filename.replace('\\', '/');
        base = base.substring(base.lastIndexOf('/') + 1);
        StringBuilder sb = new StringBuilder();
        for (char ch : base.toCharArray()) {
            if (Character.isLetterOrDigit(ch) || ch == '.' || ch == '-' || ch == '(' || ch == ')' || ch == '_') {
                sb.append(ch);
            }
        }
        String safe = sb.toString();
        if (safe.isBlank() || safe.startsWith(".")) {
            throw new IllegalArgumentException("文件名非法: " + filename);
        }
        // 自审：文件名长度上限（object_key=前缀+UUID+safe ≤ VARCHAR(500)；超长曾触发 500）
        if (safe.length() > 380) {
            throw new IllegalArgumentException("文件名过长（最大 380 字符）");
        }
        int dot = safe.lastIndexOf('.');
        if (dot < 0 || dot == safe.length() - 1) {
            throw new IllegalArgumentException("缺少扩展名: " + safe);
        }
        String ext = safe.substring(dot + 1).toLowerCase(Locale.ROOT);
        if ("jpeg".equals(ext)) {
            ext = "jpg";
        }
        if (!IMAGE_EXT.contains(ext)) {
            throw new IllegalArgumentException("不支持的图片扩展名: " + ext + "（支持 " + IMAGE_EXT + "）");
        }
        if (body == null || body.length == 0) {
            throw new IllegalArgumentException("请求体为空");
        }
        if (body.length > maxBytes) {
            throw new IllegalArgumentException("文件超过上传上限（" + maxBytes + " 字节）");
        }


        String effectiveGallery = (galleryId != null && !galleryId.isBlank())
                ? galleryId : defaultGalleryId(userId);
        // categoryId 校验先于幂等去重：非法目标（不存在/跨图库）必须显式失败，
        // 不得被同内容旧照片的幂等返回掩盖。
        String categoryPrefix = null;
        String targetCategoryId = null;
        if (categoryId != null && !categoryId.isBlank()) {
            com.bb_docs.hermitix.vision.mapper.CategoryMapper cats =
                    data.mapper(com.bb_docs.hermitix.vision.mapper.CategoryMapper.class);
            com.bb_docs.hermitix.vision.model.Category target = cats.findById(categoryId);
            if (target == null) {
                throw new IllegalArgumentException("目标分类不存在");
            }
            // 分类目前按用户维度创建（V2 语义，gallery_id 可空）；有归属时才校验图库匹配。
            if (target.getGalleryId() != null && !target.getGalleryId().equals(effectiveGallery)) {
                throw new IllegalArgumentException("目标分类不属于该图库");
            }
            // 分类名作为对象键目录段：禁路径分隔符与 ..（防对象键逃逸出图库前缀）。
            String catName = target.getName() == null ? "" : target.getName();
            if (catName.contains("/") || catName.contains("\\") || catName.contains("..")) {
                throw new IllegalArgumentException("分类名含非法字符（/ 或 \\ 或 ..），无法作为存储目录");
            }
            com.bb_docs.hermitix.vision.model.Gallery g =
                    data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findById(effectiveGallery);
            String prefix = (g != null && g.getPrefix() != null && !g.getPrefix().isBlank()) ? g.getPrefix() : "photos/";
            categoryPrefix = prefix + target.getName() + "/";
            targetCategoryId = target.getId();
        }
        // v2：内容哈希（字节在手直接算）
        String contentHash;
        try {
            contentHash = java.util.HexFormat.of().formatHex(
                    java.security.MessageDigest.getInstance("SHA-256").digest(body));
        } catch (Exception hashFailure) {
            contentHash = null;
        }
        // VC-20：同图库内容哈希幂等去重（网络重试/双击上传不再产生重复照片）
        // 自审：去重须先于写入——否则重复上传每次都落一个存储孤儿（无任何照片行引用，反复累积）
        if (contentHash != null) {
            java.util.Optional<Photo> dup = photos.findByGalleryAndHash(effectiveGallery, contentHash);
            if (dup.isPresent()) {
                return dup.get();
            }
        }

        // 第294轮：键目录优先级——分类前缀（既有语义）> 相册绑定前缀 > photos/upload/
        String dirPrefix = categoryPrefix != null ? categoryPrefix
                : (albumTarget != null && albumTarget.keyPrefix() != null && !albumTarget.keyPrefix().isBlank()
                        ? albumTarget.keyPrefix() : "photos/upload/");
        String objectKey = dirPrefix + UUID.randomUUID() + "-" + safe;
        VisionThumbService.ContentWriter effectiveWriter = targetWriter != null ? targetWriter : writer;
        effectiveWriter.write(objectKey, body, contentType(ext));

        ExifMeta.Meta meta;
        try {
            meta = ExifMeta.read(new ByteArrayInputStream(body), objectKey);
        } catch (Exception failure) {
            meta = null;
        }

        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId == null || userId.isBlank() ? "local" : userId);
        p.setObjectKey(objectKey);
        p.setGalleryId(effectiveGallery);
        p.setContentHash(contentHash);
        p.setFileSize((long) body.length);
        if (meta != null) {
            p.setWidth(meta.width());
            p.setHeight(meta.height());
        }
        if (p.getWidth() == null || p.getHeight() == null) {
            // 无 EXIF 的源（普通 PNG 等）：ImageIO 解码兜底取宽高
            try {
                java.awt.image.BufferedImage decoded = javax.imageio.ImageIO.read(new ByteArrayInputStream(body));
                if (decoded != null) {
                    p.setWidth(decoded.getWidth());
                    p.setHeight(decoded.getHeight());
                }
            } catch (Exception ignored) {
                // 保持 null（宽高未知）
            }
        }
        p.setFormat(ext);
        // 第294轮：行内记录写入时有效存储位置（相册绑定 profile；空=全局默认）
        p.setStorageProfileId(albumTarget != null ? albumTarget.storageProfileId() : null);
        // 拍摄时间缺省取上传时间（保证出现在时间线；EXIF 有则用 EXIF）
        p.setTakenAt(meta != null && meta.takenAt() != null ? meta.takenAt() : LocalDateTime.now());
        p.setCreatedAt(LocalDateTime.now());
        photos.insert(p);
        if (targetCategoryId != null) {
            data.mapper(com.bb_docs.hermitix.vision.mapper.CategoryMapper.class)
                    .insertPhotoLink(java.util.UUID.randomUUID().toString(), targetCategoryId, p.getId());
        }

        VisionThumbService.generate(body, objectKey, effectiveWriter).ifPresent(key -> {
            photos.setThumbKey(p.getId(), key);
            p.setThumbKey(key);
        });
        // 第294轮：相册上传自动挂链（幂等——重复挂链不重复插入；唯一索引 uk_vision_album_photo 同款防护）
        if (albumTarget != null && albumTarget.albumId() != null && !albumTarget.albumId().isBlank()) {
            com.bb_docs.hermitix.vision.mapper.AlbumMapper albums =
                    data.mapper(com.bb_docs.hermitix.vision.mapper.AlbumMapper.class);
            boolean linked = albums.listPhotos(albumTarget.albumId()).stream()
                    .anyMatch(x -> x.getId().equals(p.getId()));
            if (!linked) {
                albums.insertPhoto(UUID.randomUUID().toString(), albumTarget.albumId(), p.getId());
            }
        }
        return p;
    }

    private static String contentType(String ext) {
        return switch (ext) {
            case "jpg" -> "image/jpeg";
            case "png" -> "image/png";
            case "gif" -> "image/gif";
            case "bmp" -> "image/bmp";
            case "webp" -> "image/webp";
            case "heic" -> "image/heic";
            case "heif" -> "image/heif";
            case "tiff" -> "image/tiff";
            case "avif" -> "image/avif";
            case "jxl" -> "image/jxl";
            default -> "application/octet-stream";
        };
    }

    /** 用户默认图库（无则创建，prefix=存储根） */
    private String defaultGalleryId(String userId) {
        com.bb_docs.hermitix.vision.mapper.GalleryMapper gm = data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class);
        com.bb_docs.hermitix.vision.model.Gallery found = gm.findDefault(userId);
        if (found != null) {
            return found.getId();
        }
        com.bb_docs.hermitix.vision.model.Gallery created = new com.bb_docs.hermitix.vision.model.Gallery();
        created.setId(UUID.randomUUID().toString());
        created.setOwnerId(userId);
        created.setName("默认图库");
        created.setPrefix("photos/");
        created.setCreatedAt(LocalDateTime.now());
        gm.insert(created);
        gm.insertMember(created.getId(), userId, "owner");
        return created.getId();
    }
}
