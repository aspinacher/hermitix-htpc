package com.bb_docs.hermitix.vision.service;

import com.drew.imaging.ImageMetadataReader;
import com.drew.metadata.Metadata;
import com.drew.metadata.exif.ExifIFD0Directory;
import com.drew.metadata.exif.ExifSubIFDDirectory;

import java.io.InputStream;
import java.time.LocalDateTime;

/** EXIF 提取（VI-1）：拍摄时间 DateTimeOriginal/Modify + 宽高；解析失败回退 null（调用方再回退）。 */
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
