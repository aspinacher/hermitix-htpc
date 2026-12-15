package com.bb_docs.hermitix.vision.service;

import com.drew.imaging.ImageMetadataReader;
import com.drew.metadata.Metadata;
import com.drew.metadata.exif.ExifIFD0Directory;
import com.drew.metadata.exif.ExifSubIFDDirectory;
import com.drew.metadata.heif.HeifDirectory;

import java.io.InputStream;
import java.time.LocalDateTime;

/**
 * EXIF 提取（VI-1）：拍摄时间 DateTimeOriginal/Modify + 宽高；解析失败回退 null（调用方再回退）。
 * HEIC/HEIF 宽高回退（VIS-15 批零依赖探测落点）：HeifDirectory 的 Width/Height 来自 ispe 盒
 * （ImageSpatialExtentsProperty，metadata-extractor 2.19.0 既有能力，零新依赖）。AVIF 经
 * FileTypeDetector 走 QuickTime 路径、JXL 无 handler——均不产生 HeifDirectory，store-only 语义不受影响。
 */
public final class ExifMeta {

    /** 解析结果；width/height/takenAt 均可为 null（非图片或无 EXIF）。 */
    public record Meta(Integer width, Integer height, LocalDateTime takenAt, String format) {
    }

    private ExifMeta() {
    }

    public static Meta read(InputStream in, String key) {
        try {
            Metadata metadata = ImageMetadataReader.readMetadata(in);
            Integer w = null, h = null;
            var dir = metadata.getFirstDirectoryOfType(ExifIFD0Directory.class);
            if (dir != null) {
                if (dir.containsTag(ExifIFD0Directory.TAG_IMAGE_WIDTH)) {
                    w = dir.getInteger(ExifIFD0Directory.TAG_IMAGE_WIDTH);
                }
                if (dir.containsTag(ExifIFD0Directory.TAG_IMAGE_HEIGHT)) {
                    h = dir.getInteger(ExifIFD0Directory.TAG_IMAGE_HEIGHT);
                }
            }
            // HEIC/HEIF：ispe 宽高回退（HeifDirectory 可能多个——容器属性与图像属性各一，
            // 逐目录找首个带 tag 者）。真机 HEIC 实地验证待验证（本机无真实样本：ffmpeg 无 heic
            // muxer；容器级行为经合成最小 HEIC 验证，见 VisionFormatChainTest 固定夹具）。
            if (w == null || h == null) {
                for (HeifDirectory heif : metadata.getDirectoriesOfType(HeifDirectory.class)) {
                    if (w == null && heif.containsTag(HeifDirectory.TAG_IMAGE_WIDTH)) {
                        w = heif.getInteger(HeifDirectory.TAG_IMAGE_WIDTH);
                    }
                    if (h == null && heif.containsTag(HeifDirectory.TAG_IMAGE_HEIGHT)) {
                        h = heif.getInteger(HeifDirectory.TAG_IMAGE_HEIGHT);
                    }
                    if (w != null && h != null) {
                        break;
                    }
                }
            }
            LocalDateTime taken = null;
            var sub = metadata.getFirstDirectoryOfType(ExifSubIFDDirectory.class);
            if (sub != null && sub.getDate(ExifSubIFDDirectory.TAG_DATETIME_ORIGINAL) != null) {
                taken = LocalDateTime.ofInstant(
                        sub.getDate(ExifSubIFDDirectory.TAG_DATETIME_ORIGINAL).toInstant(),
                        java.time.ZoneId.systemDefault());
            }
            return new Meta(w, h, taken, extOf(key));
        } catch (Exception failure) {
            return new Meta(null, null, null, extOf(key));
        }
    }

    private static String extOf(String key) {
        int dot = key.lastIndexOf('.');
        return dot > 0 && dot < key.length() - 1 ? key.substring(dot + 1).toLowerCase(java.util.Locale.ROOT) : "";
    }
}
