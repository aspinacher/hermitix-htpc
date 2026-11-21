package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionConvertService;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import javax.imageio.ImageIO;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** VI-12：格式转换/规格化——jpg 目标+质量、派生 key 幂等复用、降采样保比例、非法目标/源报错。 */
class VisionConvertServiceTest {

    private VisionH2DataAccess data;
    private PhotoMapper photos;
    private Map<String, byte[]> written;
    private Map<String, String> writtenTypes;
    private VisionConvertService convert;
    private String pngPhotoId;

    /** 生成真实 PNG（16x12 ARGB 渐变），作为「原图」字节 */
    static byte[] pngBytes(int w, int h) throws IOException {
        BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB);
        for (int y = 0; y < h; y++) {
            for (int x = 0; x < w; x++) {
                img.setRGB(x, y, (x * 255 / Math.max(1, w - 1)) << 16 | (y * 255 / Math.max(1, h - 1)) << 8 | 0xff);
            }
        }
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        ImageIO.write(img, "png", bos);
        return bos.toByteArray();
    }

    @BeforeEach
    void setUp() throws IOException {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        byte[] original = pngBytes(16, 12);
        photos = data.mapper(PhotoMapper.class);
        written = new HashMap<>();
        writtenTypes = new HashMap<>();
        convert = new VisionConvertService(
                photos,
                key -> new ByteArrayInputStream(original),   // 原图总是可读
                (key, bytes, type) -> { written.put(key, bytes); writtenTypes.put(key, type); });
        // 扫描一张 png 入库
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> VisionScanServiceTest.objects("photos/2026/05/IMG_0001.png"),
                k -> new ByteArrayInputStream(new byte[0]));
        scan.scan(null, "u1");
        pngPhotoId = photos.timeline(gid(), null, 10, 0).get(0).getId();
    }

    @Test
    @DisplayName("png → jpg(q80)：新照片入库、派生 key、内容可解码、尺寸不变")
    void convertToJpgWithQuality() throws IOException {
        Photo src = photos.findById(pngPhotoId);
        VisionConvertService.Result r = convert.convert(src, "jpg", 80, null, null);
        assertFalse(r.reused());
        assertEquals("photos/2026/05/IMG_0001-conv-q80.jpg", r.photo().getObjectKey());
        assertEquals("jpg", r.photo().getFormat());
        assertEquals(16, r.photo().getWidth());
        assertEquals(12, r.photo().getHeight());
        assertEquals("image/jpeg", writtenTypes.get(r.photo().getObjectKey()));
        BufferedImage decoded = ImageIO.read(new ByteArrayInputStream(written.get(r.photo().getObjectKey())));
        assertNotNull(decoded);
        assertEquals(16, decoded.getWidth());
        assertEquals(12, decoded.getHeight());
        assertEquals(2, photos.count(), "派生图入库为独立照片行");
    }

    @Test
    @DisplayName("重复转换幂等：同一参数复用已有派生对象")
    void repeatedConvertReuses() {
        Photo src = photos.findById(pngPhotoId);
        VisionConvertService.Result first = convert.convert(src, "png", null, null, null);
        assertFalse(first.reused());
        VisionConvertService.Result second = convert.convert(src, "png", null, null, null);
        assertTrue(second.reused());
        assertEquals(first.photo().getId(), second.photo().getId());
        assertEquals(2, photos.count());
    }

    @Test
    @DisplayName("规格化降采样：maxWidth=8 → 8x6（保比例）")
    void downscaleKeepsAspect() {
        Photo src = photos.findById(pngPhotoId);
        VisionConvertService.Result r = convert.convert(src, "png", null, 8, null);
        assertEquals(8, r.photo().getWidth());
        assertEquals(6, r.photo().getHeight());
    }

    @Test
    @DisplayName("非法输入：不支持的 webp 目标 / 无法解码的源 → IllegalArgumentException")
    void rejectsInvalidInput() {
        Photo src = photos.findById(pngPhotoId);
        IllegalArgumentException badTarget = assertThrows(IllegalArgumentException.class,
                () -> convert.convert(src, "webp", null, null, null));
        assertTrue(badTarget.getMessage().contains("不支持的目标格式"));

        VisionConvertService garbage = new VisionConvertService(
                photos, k -> new ByteArrayInputStream(new byte[]{1, 2, 3, 4}),
                (k, b, t) -> { });
        IllegalArgumentException badSource = assertThrows(IllegalArgumentException.class,
                () -> garbage.convert(src, "jpg", null, null, null));
        assertTrue(badSource.getMessage().contains("无法解码"));
    }

    /** v2：扫描自动创建的默认图库 id（图库作用域查询用） */
    private String gid() {
        return data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId();
    }
}
