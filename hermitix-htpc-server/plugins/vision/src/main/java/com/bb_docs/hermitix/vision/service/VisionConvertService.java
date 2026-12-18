package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Photo;

import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageWriteParam;
import javax.imageio.ImageWriter;
import javax.imageio.stream.ImageOutputStream;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * 图片格式转换/规格化（VI-12，用户 2026-11-21 需求「支持图片格式化，格式转换」）：
 * 原图读出 → ImageIO 解码 → 可选降采样（保比例，只缩不放）→ 编码目标格式 → 写回对象存储为新派生对象并入库。
 * 幂等：派生 object_key 确定性命名（原 key 去扩展名 + -conv[-qNN] + .目标扩展名），已存在即复用不重复生成。
 * 目标格式 v1：jpg/png/bmp/gif（JDK ImageIO 原生，零新依赖）；jpeg 别名 jpg。
 * 源解码覆盖：jpg/png/gif/bmp（JDK 原生）+ tiff/psd/webp（TwelveMonkeys imageio-tiff/psd/webp 既有依赖，
 * 零新依赖；VIS-15 批实测 webp 源可解码转换）。heic/avif/jxl 源服务端不可解码——客户端经
 * thumb-source 登记预览 JPEG（VC-17 链路）；AVIF/JXL 裁决已定（2026-12-16）：store-only，
 * 服务端解码不做（无 Central 成熟纯 Java 方案；ffmpeg 管线列 backlog）。
 * webp 目标不变：TwelveMonkeys webp 插件只读无 writer。
 */
public final class VisionConvertService {

    public static final List<String> TARGETS = List.of("jpg", "png", "bmp", "gif");

    private static final Map<String, String> CONTENT_TYPES = Map.of(
            "jpg", "image/jpeg", "png", "image/png", "bmp", "image/bmp", "gif", "image/gif");

    /** 对象内容缝：生产 VisionStorage::readContent；测试内存替身。 */
    public interface ContentReader {
        InputStream read(String key);
    }

    /** 对象写入缝：生产 VisionStorage::put；测试内存替身。 */
    public interface ContentWriter {
        void write(String key, byte[] bytes, String contentType);
    }

    public record Result(Photo photo, boolean reused) {
    }

    private final PhotoMapper photos;
    private final ContentReader reader;
    private final ContentWriter writer;

    public VisionConvertService(com.bb_docs.hermitix.server.api.spi.DataAccess data, VisionStorage storage) {
        this(data.mapper(PhotoMapper.class), storage::readContent, storage::put);
    }

    public VisionConvertService(PhotoMapper photos, ContentReader reader, ContentWriter writer) {
        this.photos = photos;
        this.reader = reader;
        this.writer = writer;
    }

    /** 派生 key：photos/2026/05/IMG_0001.jpg + jpg + q80 → photos/2026/05/IMG_0001-conv-q80.jpg
     *  自审：尺寸必须进键——否则 maxWidth=2048 的转换会复用 maxWidth=1024 的旧派生图（参数遗漏导致误复用） */
    static String derivedKey(String key, String target, Integer quality, Integer maxWidth, Integer maxHeight) {
        int dot = key.lastIndexOf('.');
        String stem = dot > 0 ? key.substring(0, dot) : key;
        String suffix = "jpg".equals(target) && quality != null ? "-q" + quality : "";
        String dims = "";
        if (maxWidth != null || maxHeight != null) {
            dims = "-" + (maxWidth == null ? "x" : maxWidth) + "x" + (maxHeight == null ? "x" : maxHeight);
        }
        return stem + "-conv" + suffix + dims + "." + target;
    }

    public Result convert(Photo src, String target, Integer quality, Integer maxWidth, Integer maxHeight) {
        return convert(src, target, quality, maxWidth, maxHeight, null, null);
    }

    /**
     * 第294轮·绑定路由：readerOverride/writerOverride=按源行 profile 解析的绑定存储缝
     * （null=构造期全局缝，既有调用不变）。派生行继承源行 storage_profile_id——
     * 派生对象与源对象同存储（convert 输出绑定感知）。
     */
    public Result convert(Photo src, String target, Integer quality, Integer maxWidth, Integer maxHeight,
                          ContentReader readerOverride, ContentWriter writerOverride) {
        if (!TARGETS.contains(target)) {
            throw new IllegalArgumentException("不支持的目标格式: " + target + "（支持 " + TARGETS + "）");
        }
        ContentReader effectiveReader = readerOverride != null ? readerOverride : this.reader;
        ContentWriter effectiveWriter = writerOverride != null ? writerOverride : this.writer;
        String newKey = derivedKey(src.getObjectKey(), target, quality, maxWidth, maxHeight);
        Photo existing = photos.findByKeys(List.of(newKey)).stream().findFirst().orElse(null);
        if (existing != null) {
            return new Result(existing, true);
        }

        BufferedImage image;
        try (InputStream in = effectiveReader.read(src.getObjectKey())) {
            image = ImageIO.read(in);
        } catch (IOException failure) {
            throw new IllegalStateException("原图读取失败: " + src.getObjectKey(), failure);
        }
        if (image == null) {
            throw new IllegalArgumentException("无法解码的图片源（heic/avif/jxl 等服务端不支持格式）: " + src.getObjectKey());
        }
        BufferedImage scaled = downscale(image, maxWidth, maxHeight);
        BufferedImage finalImage = "jpg".equals(target) ? flatten(scaled) : scaled;

        byte[] bytes = encode(finalImage, target, quality);
        effectiveWriter.write(newKey, bytes, CONTENT_TYPES.get(target));

        Photo out = new Photo();
        out.setId(UUID.randomUUID().toString());
        out.setUserId(src.getUserId());
        out.setObjectKey(newKey);
        // 第294轮：派生行继承源行存储位置（同 profile；空=全局默认）
        out.setStorageProfileId(src.getStorageProfileId());
        out.setFileSize((long) bytes.length);
        out.setWidth(finalImage.getWidth());
        out.setHeight(finalImage.getHeight());
        out.setFormat(target);
        out.setTakenAt(src.getTakenAt());
        out.setCreatedAt(LocalDateTime.now());
        photos.insert(out);
        return new Result(out, false);
    }

    /** 降采样：maxWidth/maxHeight 为上限，保比例只缩不放；无上限或无需缩放返回原图 */
    static BufferedImage downscale(BufferedImage src, Integer maxWidth, Integer maxHeight) {
        if (maxWidth == null && maxHeight == null) {
            return src;
        }
        if (maxWidth != null && maxWidth < 1) {
            throw new IllegalArgumentException("maxWidth 需 >= 1");
        }
        if (maxHeight != null && maxHeight < 1) {
            throw new IllegalArgumentException("maxHeight 需 >= 1");
        }
        int w = src.getWidth();
        int h = src.getHeight();
        double scale = 1.0;
        if (maxWidth != null) {
            scale = Math.min(scale, maxWidth / (double) w);
        }
        if (maxHeight != null) {
            scale = Math.min(scale, maxHeight / (double) h);
        }
        if (scale >= 1.0) {
            return src;
        }
        int nw = Math.max(1, (int) Math.round(w * scale));
        int nh = Math.max(1, (int) Math.round(h * scale));
        int type = src.getColorModel().hasAlpha() ? BufferedImage.TYPE_INT_ARGB : BufferedImage.TYPE_INT_RGB;
        BufferedImage out = new BufferedImage(nw, nh, type);
        Graphics2D g = out.createGraphics();
        try {
            g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR);
            g.drawImage(src, 0, 0, nw, nh, null);
        } finally {
            g.dispose();
        }
        return out;
    }

    /** jpg 目标：alpha 平铺到白底（JDK JPEG writer 不接受 ARGB） */
    static BufferedImage flatten(BufferedImage src) {
        BufferedImage out = new BufferedImage(src.getWidth(), src.getHeight(), BufferedImage.TYPE_INT_RGB);
        Graphics2D g = out.createGraphics();
        try {
            g.drawImage(src, 0, 0, java.awt.Color.WHITE, null);
        } finally {
            g.dispose();
        }
        return out;
    }

    private static byte[] encode(BufferedImage image, String target, Integer quality) {
        try {
            ByteArrayOutputStream bos = new ByteArrayOutputStream();
            if ("jpg".equals(target)) {
                float q = quality == null ? 0.85f : Math.max(0.01f, Math.min(1.0f, quality / 100f));
                ImageWriter writer = ImageIO.getImageWritersByFormatName("jpg").next();
                ImageWriteParam param = writer.getDefaultWriteParam();
                param.setCompressionMode(ImageWriteParam.MODE_EXPLICIT);
                param.setCompressionQuality(q);
                try (ImageOutputStream stream = ImageIO.createImageOutputStream(bos)) {
                    writer.setOutput(stream);
                    writer.write(null, new IIOImage(image, null, null), param);
                    stream.flush();
                } finally {
                    writer.dispose();
                }
            } else if (!ImageIO.write(image, target, bos)) {
                throw new IllegalStateException("编码失败: " + target);
            }
            if (bos.size() == 0) {
                throw new IllegalStateException("编码结果为空: " + target);
            }
            return bos.toByteArray();
        } catch (IOException failure) {
            throw new IllegalStateException("图片编码失败: " + target, failure);
        }
    }
}
