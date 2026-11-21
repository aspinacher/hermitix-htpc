package com.bb_docs.hermitix.vision.service;

import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageWriteParam;
import javax.imageio.ImageWriter;
import javax.imageio.stream.ImageOutputStream;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Optional;

/**
 * 缩略图生成（VI-10，hermitix-vision/docs/02）：原图解码 → 降采样到 ≤512px（保比例只缩不放）
 * → jpg q0.85 → 写入派生对象 &lt;key&gt;.thumb.jpg。thumb 端点优先返回该对象，回退原图。
 * 解码失败（webp/heic 等）返回 Optional.empty()，调用方保持 thumb_key=NULL（回退原图）。
 */
public final class VisionThumbService {

    public static final int MAX_DIM = 512;

    public interface ContentReader {
        InputStream read(String key);
    }

    public interface ContentWriter {
        void write(String key, byte[] bytes, String contentType);
    }

    private VisionThumbService() {
    }

    public static String thumbKeyOf(String objectKey) {
        return objectKey + ".thumb.jpg";
    }

    /** 从对象存储读取并生成缩略图（扫描/上传路径） */
    public static Optional<String> generate(String objectKey, ContentReader reader, ContentWriter writer) {
        BufferedImage image;
        try (InputStream in = reader.read(objectKey)) {
            image = ImageIO.read(in);
        } catch (Exception failure) {
            return Optional.empty();
        }
        if (image == null) {
            return Optional.empty();
        }
        return generate(image, objectKey, writer);
    }

    /** 从内存字节生成缩略图（上传路径：字节已在手，免二次读对象） */
    public static Optional<String> generate(byte[] content, String objectKey, ContentWriter writer) {
        BufferedImage image;
        try {
            image = ImageIO.read(new ByteArrayInputStream(content));
        } catch (Exception failure) {
            return Optional.empty();
        }
        if (image == null) {
            return Optional.empty();
        }
        return generate(image, objectKey, writer);
    }

    private static Optional<String> generate(BufferedImage src, String objectKey, ContentWriter writer) {
        try {
            BufferedImage scaled = downscale(src, MAX_DIM);
            ByteArrayOutputStream bos = new ByteArrayOutputStream();
            ImageWriter w = ImageIO.getImageWritersByFormatName("jpg").next();
            ImageWriteParam p = w.getDefaultWriteParam();
            p.setCompressionMode(ImageWriteParam.MODE_EXPLICIT);
            p.setCompressionQuality(0.85f);
            try (ImageOutputStream s = ImageIO.createImageOutputStream(bos)) {
                w.setOutput(s);
                w.write(null, new IIOImage(scaled, null, null), p);
                s.flush();
            } finally {
                w.dispose();
            }
            String thumbKey = thumbKeyOf(objectKey);
            writer.write(thumbKey, bos.toByteArray(), "image/jpeg");
            return Optional.of(thumbKey);
        } catch (Exception failure) {
            return Optional.empty();
        }
    }

    private static BufferedImage downscale(BufferedImage src, int maxDim) {
        int w = src.getWidth();
        int h = src.getHeight();
        double scale = Math.min(1.0, maxDim / (double) Math.max(w, h));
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
}
