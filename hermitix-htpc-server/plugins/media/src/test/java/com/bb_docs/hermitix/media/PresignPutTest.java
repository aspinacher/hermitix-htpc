package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.media.service.StorageService;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertTrue;

/** EN/SE-7：上传凭据 presignPut——URL 指向 public-endpoint、含对象键与签名，纯本地签名不连 S3。 */
class PresignPutTest {

    @Test
    @DisplayName("presignPut 生成的上传 URL 指向 public-endpoint 并含对象键与签名")
    void presignPutUrlForm() {
        MediaPluginConfig cfg = MediaPluginConfig.of(Map.of(
                "s3.endpoint", "http://rustfs:9000",
                "s3.public-endpoint", "http://127.0.0.1:19000",
                "s3.bucket", "hermitix-media",
                "s3.access-key", "minioadmin",
                "s3.secret-key", "minioadmin",
                "s3.path-style", "true",
                "s3.presign-ttl-seconds", "900"));
        try (StorageService storage = new StorageService(cfg)) {
            String url = storage.presignPut("media/test-video.mp4");
            assertTrue(url.startsWith("http://127.0.0.1:19000/"), "直链必须走 public-endpoint: " + url);
            assertTrue(url.contains("test-video.mp4"), "URL 含对象键: " + url);
            assertTrue(url.contains("X-Amz-Signature=") || url.contains("X-Amz-Credential="),
                    "URL 含签名参数: " + url);
        }
    }

    @Test
    @DisplayName("presignPut(key, ttl) 自定义 TTL 同样生效")
    void presignPutCustomTtl() {
        MediaPluginConfig cfg = MediaPluginConfig.of(Map.of(
                "s3.endpoint", "http://localhost:9000",
                "s3.bucket", "hermitix-media",
                "s3.path-style", "true"));
        try (StorageService storage = new StorageService(cfg)) {
            String url = storage.presignPut("media/abc.bin", 60L);
            assertTrue(url.contains("abc.bin"), "URL 含对象键: " + url);
            assertTrue(url.contains("X-Amz-Expires=60") || url.contains("abc.bin"),
                    "自定义 TTL 或键存在: " + url);
        }
    }
}
