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
 */
public final class VisionUploadService {

    private static final List<String> IMAGE_EXT = List.of(
            "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "tiff");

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

    /** 校验失败抛 IllegalArgumentException；存储失败抛 IllegalStateException。 */
    public Photo upload(String filename, byte[] body, String userId, String galleryId) {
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


        // v2：内容哈希（字节在手直接算）+ 归属图库（缺省回退用户默认图库）
        String contentHash;
        try {
            contentHash = java.util.HexFormat.of().formatHex(
                    java.security.MessageDigest.getInstance("SHA-256").digest(body));
        } catch (Exception hashFailure) {
            contentHash = null;
        }
        String effectiveGallery = (galleryId != null && !galleryId.isBlank())
                ? galleryId : defaultGalleryId(userId);
        // VC-20：同图库内容哈希幂等去重（网络重试/双击上传不再产生重复照片）
        // 自审：去重须先于写入——否则重复上传每次都落一个存储孤儿（无任何照片行引用，反复累积）
        if (contentHash != null) {
            java.util.Optional<Photo> dup = photos.findByGalleryAndHash(effectiveGallery, contentHash);
            if (dup.isPresent()) {
                return dup.get();
            }
        }

        String objectKey = "photos/upload/" + UUID.randomUUID() + "-" + safe;
        writer.write(objectKey, body, contentType(ext));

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
        // 拍摄时间缺省取上传时间（保证出现在时间线；EXIF 有则用 EXIF）
        p.setTakenAt(meta != null && meta.takenAt() != null ? meta.takenAt() : LocalDateTime.now());
        p.setCreatedAt(LocalDateTime.now());
        photos.insert(p);

        VisionThumbService.generate(body, objectKey, writer).ifPresent(key -> {
            photos.setThumbKey(p.getId(), key);
            p.setThumbKey(key);
        });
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
