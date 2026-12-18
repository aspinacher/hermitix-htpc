package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.server.api.storage.StorageAccess;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.util.Locale;
import java.util.Objects;

/**
 * 第294轮·绑定路由实现：经 storage-plugin SPI（{@link StorageAccess}）路由到相册绑定的存储 profile。
 *
 * <p>profile 类型分发由 storage-plugin 承载（StorageProfiles.access 按 type 分发：
 * S3→该 profile 的 S3 客户端闸口；LOCAL→LocalStorageAccess 本地 FS 闸口，键纪律同该客户端）——
 * 本类对类型不特判，只消费 SPI 面。
 *
 * <p>与全局实现（{@link VisionStorage} 自建 S3 客户端）的语义差异（披露口径）：
 * <ul>
 *   <li>{@link #move} 以 get+put+delete 组合实现（SPI 面无服务端 copy 缝；目标内容类型按键扩展名推断）；</li>
 *   <li>{@link #readContent} 以 byte[] 读取包装流（SPI 面 get 语义；原消费方本就整读，尺寸守卫不变）；</li>
 *   <li>绑定 profile 的桶/目录由 storage-plugin 侧管理（vision 不代建桶；LOCAL 目录在首次写入时物化）。</li>
 * </ul>
 */
public final class ProfileVisionObjectIO implements VisionObjectIO {

    private final StorageAccess access;

    public ProfileVisionObjectIO(StorageAccess access) {
        this.access = Objects.requireNonNull(access, "access");
    }

    @Override
    public void put(String key, byte[] bytes, String contentType) {
        access.put(key, bytes, contentType);
    }

    @Override
    public InputStream readContent(String key) {
        return new ByteArrayInputStream(access.get(key));
    }

    @Override
    public void move(String fromKey, String toKey) {
        byte[] data = access.get(fromKey);
        access.put(toKey, data, contentTypeOfKey(toKey));
        access.delete(fromKey);
    }

    @Override
    public void deleteObject(String key) {
        access.delete(key);
    }

    @Override
    public String presignGetUrl(String key, long ttlSeconds) {
        return access.presignGet(key, ttlSeconds);
    }

    /** 键扩展名 → 内容类型（move 目标写回用；与 vision contentTypeOf 同小集合）。 */
    static String contentTypeOfKey(String key) {
        String lower = key == null ? "" : key.toLowerCase(Locale.ROOT);
        int dot = lower.lastIndexOf('.');
        String ext = dot < 0 ? "" : lower.substring(dot + 1);
        return switch (ext) {
            case "jpg", "jpeg" -> "image/jpeg";
            case "png" -> "image/png";
            case "gif" -> "image/gif";
            case "webp" -> "image/webp";
            case "bmp" -> "image/bmp";
            case "heic" -> "image/heic";
            case "heif" -> "image/heif";
            case "tiff", "tif" -> "image/tiff";
            case "avif" -> "image/avif";
            case "jxl" -> "image/jxl";
            default -> "application/octet-stream";
        };
    }
}
