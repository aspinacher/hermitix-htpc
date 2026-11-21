package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import com.bb_docs.hermitix.vision.service.VisionThumbService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.io.ByteArrayInputStream;
import java.time.Instant;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Map;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/** VI-1：照片扫描——幂等、非图片跳过、taken_at 回退 lastModified、EXIF 缺失降级（内存替身，不连 S3）。 */
class VisionScanServiceTest {

    private VisionH2DataAccess data;
    private VisionScanService scan;

    static List<S3Object> objects(String... keys) {
        List<S3Object> out = new ArrayList<>();
        Instant taken = Instant.parse("2026-05-01T10:00:00Z");
        for (String k : keys) {
            out.add(S3Object.builder().key(k).size(2048L).lastModified(taken).build());
        }
        return out;
    }

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.vision.mapper.VisionMappers.all());
        // 内存 ContentReader：非图片字节（EXIF 解析回退路径）
        scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> objects(
                        "photos/2026/05/IMG_0001.jpg",
                        "photos/2026/05/IMG_0002.png",
                        "photos/2026/05/readme.txt"),
                key -> new ByteArrayInputStream(pngBytes()));
    }

    @Test
    @DisplayName("首扫：2 张图片入库（txt 跳过），taken_at 回退 lastModified，format 提取")
    void firstScanInsertsPhotos() {
        VisionScanService.Result r = scan.scan(null, "u1");
        assertEquals(2, r.added());
        assertEquals(1, r.skipped());
        assertEquals(2, data.mapper(PhotoMapper.class).count());

        List<Photo> items = data.mapper(PhotoMapper.class).timeline(gid(), null, 10, 0);
        assertEquals(2, items.size());
        Photo p = items.get(0);
        assertNotNull(p.getTakenAt(), "EXIF 缺失时回退 lastModified");
        String fmt = p.getFormat();
        assertTrue(fmt.equals("jpg") || fmt.equals("png"), "format 取自扩展名: " + fmt);
        assertNull(p.getWidth(), "非图片内容 EXIF 解析回退 → 宽高为空（后续重扫可补齐）");
    }

    @Test
    @DisplayName("重复扫描幂等：added/refreshed 归零")
    void repeatedScanIsIdempotent() {
        scan.scan(null, "u1");
        VisionScanService.Result r2 = scan.scan(null, "u1");
        assertEquals(0, r2.added());
        assertEquals(0, r2.refreshed());
    }

    @Test
    @DisplayName("时间线：按日期过滤生效")
    void timelineFiltersByDate() {
        scan.scan(null, "u1");
        List<Photo> all = data.mapper(PhotoMapper.class).timeline(gid(), null, 10, 0);
        String date = all.get(0).getTakenAt().toLocalDate().toString();
        List<Photo> filtered = data.mapper(PhotoMapper.class).timeline(gid(), date, 10, 0);
        assertEquals(2, filtered.size());
        List<Photo> none = data.mapper(PhotoMapper.class).timeline(gid(), "1999-01-01", 10, 0);
        assertEquals(0, none.size());
    }

    @Test
    @DisplayName("刷新：无 EXIF 内容时不可补齐 → 不触发刷新（幂等）")
    void rescanFillsMissingMeta() throws Exception {
        scan.scan(null, "u1");
        try (var conn = data.dataSource().getConnection();
             var ps = conn.prepareStatement("UPDATE vision_photo SET width = NULL, taken_at = NULL WHERE object_key = ?")) {
            ps.setString(1, "photos/2026/05/IMG_0001.jpg");
            ps.executeUpdate();
        }
        VisionScanService.Result r = scan.scan(null, "u1");
        assertEquals(0, r.added(), "不重复插入");
        assertEquals(0, r.refreshed(), "无 EXIF 内容时不可补齐 → 不触发刷新（幂等）");
    }

    /** v2：扫描自动创建的默认图库 id（图库作用域查询用） */
    private String gid() {
        return data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId();
    }

    @Test
    @DisplayName("v2 缩略图回填：存量行 thumb_key=NULL 时重扫补生成（V-M16）")
    void thumbBackfillForLegacyRows() throws Exception {
        Map<String, byte[]> written = new HashMap<>();
        VisionThumbService.ContentWriter writer = (k, b, t) -> written.put(k, b);
        VisionScanService scanWithWriter = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> objects(
                        "photos/2026/05/IMG_0001.jpg",
                        "photos/2026/05/IMG_0002.png",
                        "photos/2026/05/readme.txt"),
                key -> new ByteArrayInputStream(pngBytes()),
                writer);
        VisionScanService.Result r1 = scanWithWriter.scan(null, "u1");
        assertEquals(2, r1.added());
        try (var conn = data.dataSource().getConnection();
             var ps = conn.prepareStatement("UPDATE vision_photo SET thumb_key = NULL")) {
            ps.executeUpdate();
        }
        written.clear();
        VisionScanService.Result r2 = scanWithWriter.scan(null, "u1");
        assertEquals(0, r2.added());
        assertEquals(2, written.size(), "两张照片均应补生成缩略图对象");
        PhotoMapper pm = data.mapper(PhotoMapper.class);
        List<Photo> items = pm.timeline(gid(), null, 10, 0);
        for (Photo p : items) {
            assertTrue(p.getThumbKey() != null && p.getThumbKey().endsWith(".thumb.jpg"),
                    "thumb_key 应已回填: " + p.getObjectKey());
            assertTrue(written.containsKey(p.getThumbKey()), "thumb 对象应在存储中");
        }
    }
    static byte[] pngBytes() {
        try {
            java.awt.image.BufferedImage img = new java.awt.image.BufferedImage(2, 2, java.awt.image.BufferedImage.TYPE_INT_RGB);
            java.io.ByteArrayOutputStream bos = new java.io.ByteArrayOutputStream();
            javax.imageio.ImageIO.write(img, "png", bos);
            return bos.toByteArray();
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }
}
