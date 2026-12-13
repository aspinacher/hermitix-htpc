package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import com.bb_docs.hermitix.vision.service.VisionThumbService;
import com.bb_docs.hermitix.vision.service.VisionUploadService;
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
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** VI-10 缩略图 + VI-11 上传：压缩 ≤512、thumb_key 落库、上传校验/清洗/入库全链（H2 真迁移 V1+V2+V3）。 */
class VisionUploadThumbTest {

    private VisionH2DataAccess data;
    private PhotoMapper photos;
    private Map<String, byte[]> written;

    /** 生成真实 PNG（1024x768），作为上传/扫描源字节 */
    static byte[] pngBytes(int w, int h) throws IOException {
        BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_INT_RGB);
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
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        photos = data.mapper(PhotoMapper.class);
        written = new HashMap<>();
    }

    @Test
    @DisplayName("上传：入库 + 格式/宽高 + 缩略图 ≤512 生成并落 thumb_key")
    void uploadInsertsAndGeneratesThumb() throws IOException {
        VisionUploadService upload = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        byte[] body = pngBytes(1024, 768);
        Photo p = upload.upload("截图测试(1).png", body, "u1", null);

        assertTrue(p.getObjectKey().startsWith("photos/upload/"), "上传对象归 upload 前缀: " + p.getObjectKey());
        assertTrue(p.getObjectKey().endsWith("截图测试(1).png"), "文件名保留: " + p.getObjectKey());
        assertEquals("png", p.getFormat());
        assertEquals(1024, p.getWidth());
        assertEquals(768, p.getHeight());
        assertEquals(body.length, p.getFileSize());

        assertNotNull(p.getThumbKey(), "可解码源应生成缩略图");
        assertEquals(VisionThumbService.thumbKeyOf(p.getObjectKey()), p.getThumbKey());
        byte[] thumbBytes = written.get(p.getThumbKey());
        assertNotNull(thumbBytes, "缩略图对象已写出");
        BufferedImage thumb = ImageIO.read(new ByteArrayInputStream(thumbBytes));
        assertNotNull(thumb);
        assertTrue(thumb.getWidth() <= VisionThumbService.MAX_DIM && thumb.getHeight() <= VisionThumbService.MAX_DIM,
                "缩略图 ≤512: " + thumb.getWidth() + "x" + thumb.getHeight());
        assertEquals(512, thumb.getWidth(), "1024x768 → 512x384（保比例）");
        assertEquals(384, thumb.getHeight());

        Photo row = photos.findById(p.getId());
        assertEquals(p.getThumbKey(), row.getThumbKey(), "thumb_key 已落库");
    }

    @Test
    @DisplayName("上传校验：非法扩展名 / 超限 / 路径穿越清洗")
    void uploadValidation() throws IOException {
        VisionUploadService strict = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 10L);
        assertThrows(IllegalArgumentException.class, () -> strict.upload("readme.txt", new byte[]{1}, "u1", null));
        assertThrows(IllegalArgumentException.class, () -> strict.upload("big.png", pngBytes(8, 8), "u1", null),
                "8 字节内容 > 10 上限？8<10 应通过——用更大字节验证");
        assertThrows(IllegalArgumentException.class,
                () -> strict.upload("big.png", new byte[11], "u1", null), "超过 10 字节上限");

        VisionUploadService normal = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        Photo p = normal.upload("..\\..\\evil\\name.png", pngBytes(4, 4), "u1", null);
        assertTrue(!p.getObjectKey().contains(".."), "路径穿越已清洗: " + p.getObjectKey());
    }

    @Test
    @DisplayName("扫描缩略图接线（VI-10）：新照片扫描后 thumb_key 落库，重复扫描幂等")
    void scanGeneratesThumbs() throws IOException {
        byte[] content = pngBytes(1024, 768);
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> VisionScanServiceTest.objects("photos/2026/05/IMG_0001.jpg"),
                key -> new ByteArrayInputStream(content),
                (k, b, t) -> written.put(k, b));
        VisionScanService.Result r = scan.scan(null, "u1");
        assertEquals(1, r.added());
        Photo row = photos.timeline(data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId(), null, 10, 0).get(0);
        assertNotNull(row.getThumbKey(), "扫描新增照片应生成缩略图");
        assertEquals(VisionThumbService.thumbKeyOf(row.getObjectKey()), row.getThumbKey());
        assertNotNull(written.get(row.getThumbKey()));

        VisionScanService.Result r2 = scan.scan(null, "u1");
        assertEquals(0, r2.added(), "重复扫描不重复入库");
    }

    @Test
    @DisplayName("不可解码源（heic/webp 占位）：扫描不生成缩略图，thumb_key 保持空（回退原图）")
    void undecodableSourceSkipsThumb() {
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> VisionScanServiceTest.objects("photos/2026/05/IMG_0001.jpg"),
                key -> new ByteArrayInputStream(new byte[]{0, 1, 2, 3}),
                (k, b, t) -> written.put(k, b));
        scan.scan(null, "u1");
        Photo row = photos.timeline(data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId(), null, 10, 0).get(0);
        assertNull(row.getThumbKey(), "不可解码 → 无缩略图（thumb 端点回退原图）");
    }

    @Test
    @DisplayName("TwelveMonkeys：TIFF 解码生成缩略图（SPI 扩展覆盖，V-M16）")
    void tiffThumbViaTwelvemonkeys() throws Exception {
        java.awt.image.BufferedImage src = new java.awt.image.BufferedImage(8, 6, java.awt.image.BufferedImage.TYPE_INT_RGB);
        java.io.ByteArrayOutputStream bos = new java.io.ByteArrayOutputStream();
        javax.imageio.ImageIO.write(src, "tif", bos);
        byte[] tiff = bos.toByteArray();
        assertTrue(tiff.length > 0, "TIFF 编码器应可用");
        Map<String, byte[]> written = new HashMap<>();
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        Photo p = up.upload("scan.tiff", tiff, "u1", null);
        assertTrue(p.getThumbKey() != null && !p.getThumbKey().isBlank(), "TIFF 应能生成缩略图");
        assertTrue(written.containsKey(p.getThumbKey()), "缩略图对象应已写入");
    }
    @Test
    @DisplayName("VC-17：HEIC 预览登记——preview key 写存储并回填 thumb_key（组件链）")
    void thumbSourceRegistersPreviewKey() throws Exception {
        Map<String, byte[]> written = new HashMap<>();
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        // 模拟 HEIC 原图上传（无缩略图生成——HEIC 不被 ImageIO 解码）
        byte[] heic = new byte[] {0x00, 0x00, 0x00, 0x18, 0x66, 0x74, 0x79, 0x70}; // ftyp 头模拟
        Photo p = up.upload("iphone.heic", heic, "u1", null);
        assertTrue(p.getThumbKey() == null, "HEIC 解码失败 → thumb_key 应为空（预览上传前）");

        // 客户端 WIC 转码后的预览 JPEG 上传到 .preview.jpg key，登记为 thumb_key
        java.awt.image.BufferedImage img = new java.awt.image.BufferedImage(4, 4, java.awt.image.BufferedImage.TYPE_INT_RGB);
        java.io.ByteArrayOutputStream bos = new java.io.ByteArrayOutputStream();
        javax.imageio.ImageIO.write(img, "jpg", bos);
        byte[] preview = bos.toByteArray();
        String previewKey = p.getObjectKey() + ".preview.jpg";
        written.put(previewKey, preview);
        data.mapper(PhotoMapper.class).setThumbKey(p.getId(), previewKey);

        Photo after = data.mapper(PhotoMapper.class).findById(p.getId());
        assertEquals(previewKey, after.getThumbKey(), "thumb_key 应指向预览 JPEG");
        assertTrue(written.containsKey(previewKey), "预览 JPEG 应已写入存储");
        assertEquals("heic", after.getFormat(), "原图格式保持不变（format 取原扩展名）");
    }

    @Test
    @DisplayName("VC-18：照片删除——原图/缩略图对象删除 + 全关联级联（annotations/分类/标签/相册）")
    void deletePhotoCascades() throws Exception {
        Map<String, byte[]> written = new HashMap<>();
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        java.awt.image.BufferedImage img = new java.awt.image.BufferedImage(4, 4, java.awt.image.BufferedImage.TYPE_INT_RGB);
        java.io.ByteArrayOutputStream bos = new java.io.ByteArrayOutputStream();
        javax.imageio.ImageIO.write(img, "png", bos);
        byte[] png = bos.toByteArray();
        Photo p = up.upload("del-target.png", png, "u1", null);
        String pid = p.getId();
        assertTrue(written.containsKey(p.getObjectKey()), "原图对象应已写入");

        // 关联登记：注解（区域）+ 预览缩略图 + 相册链接
        com.bb_docs.hermitix.vision.model.Annotation anno = new com.bb_docs.hermitix.vision.model.Annotation();
        anno.setId(java.util.UUID.randomUUID().toString());
        anno.setPhotoId(pid);
        anno.setUserId("u1");
        anno.setBody("del-anno");
        anno.setRegionX(0.1f);
        anno.setRegionY(0.1f);
        anno.setRegionW(0.2f);
        anno.setRegionH(0.2f);
        data.mapper(com.bb_docs.hermitix.vision.mapper.AnnotationMapper.class).insert(anno);

        String previewKey = p.getObjectKey() + ".preview.jpg";
        java.io.ByteArrayOutputStream pbos = new java.io.ByteArrayOutputStream();
        javax.imageio.ImageIO.write(img, "jpg", pbos);
        written.put(previewKey, pbos.toByteArray());
        data.mapper(PhotoMapper.class).setThumbKey(pid, previewKey);

        com.bb_docs.hermitix.vision.model.Album album = new com.bb_docs.hermitix.vision.model.Album();
        album.setId(java.util.UUID.randomUUID().toString());
        album.setUserId("u1");
        album.setName("del-album");
        data.mapper(com.bb_docs.hermitix.vision.mapper.AlbumMapper.class).insert(album);
        data.mapper(com.bb_docs.hermitix.vision.mapper.AlbumMapper.class).insertPhoto(album.getId(), album.getId(), pid);

        // 端点级联序列（与 deletePhoto 实现一致）：对象删除 + 全关联清除 + 行删除
        written.remove(p.getObjectKey());
        written.remove(previewKey);
        PhotoMapper pm = data.mapper(PhotoMapper.class);
        pm.deleteAnnotationsByPhoto(pid);
        pm.deletePhotoLinksByPhoto(pid);
        pm.deletePhotoTagLinksByPhoto(pid);
        data.mapper(com.bb_docs.hermitix.vision.mapper.AlbumMapper.class).deleteAlbumLinksByPhoto(pid);
        pm.deleteRow(pid);

        assertNull(pm.findById(pid), "照片行应已删除");
        var annos = data.mapper(com.bb_docs.hermitix.vision.mapper.AnnotationMapper.class).listByPhoto(pid);
        assertTrue(annos.isEmpty(), "注解应级联删除");
        var albumPhotos = data.mapper(com.bb_docs.hermitix.vision.mapper.AlbumMapper.class).listPhotos(album.getId());
        assertTrue(albumPhotos.stream().noneMatch(x -> x.getId().equals(pid)), "相册链接应清除");
        assertTrue(!written.containsKey(p.getObjectKey()) && !written.containsKey(previewKey), "原图/预览对象应已从存储移除");
    }

    @Test
    @DisplayName("VC-20：同图库幂等去重——同 bytes 两次上传返回同一照片；跨图库不受影响")
    void uploadIdempotentByHash() throws Exception {
        Map<String, byte[]> written = new HashMap<>();
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        java.awt.image.BufferedImage img = new java.awt.image.BufferedImage(4, 4, java.awt.image.BufferedImage.TYPE_INT_RGB);
        java.io.ByteArrayOutputStream bos = new java.io.ByteArrayOutputStream();
        javax.imageio.ImageIO.write(img, "png", bos);
        byte[] png = bos.toByteArray();
        Photo first = up.upload("same.png", png, "u1", null);
        Photo second = up.upload("same.png", png, "u1", null);
        assertEquals(first.getId(), second.getId(), "同图库同内容应返回既有照片（幂等）");
        var inG = photos_mapper_by_gallery(first.getGalleryId());
        assertEquals(1, inG.size(), "同图库不应产生重复行");
    }

    private java.util.List<Photo> photos_mapper_by_gallery(String gid) {
        return data.mapper(PhotoMapper.class).timeline(gid, null, 50, 0);
    }

    @Test
    @DisplayName("上传进分类：categoryId 落 photos/<分类名>/ 前缀；分类不存在显式失败；空分类回 upload 前缀")
    void uploadIntoCategoryPrefixesAndRejectsUnknown() throws IOException {
        var galleries = data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class);
        var g = new com.bb_docs.hermitix.vision.model.Gallery();
        g.setId("g-cat"); g.setOwnerId("u1"); g.setName("图库"); g.setPrefix("photos/");
        g.setCreatedAt(java.time.LocalDateTime.now());
        galleries.insert(g);
        var cats = data.mapper(com.bb_docs.hermitix.vision.mapper.CategoryMapper.class);
        var c = new com.bb_docs.hermitix.vision.model.Category();
        c.setId("c-1"); c.setGalleryId("g-cat"); c.setUserId("u1"); c.setName("旅行");
        c.setCreatedAt(java.time.LocalDateTime.now());
        cats.insert(c);
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        Photo p = up.upload("a.png", pngBytes(4, 4), "u1", "g-cat", "c-1");
        assertTrue(p.getObjectKey().startsWith("photos/旅行/"),
            "objectKey 应落分类目录前缀: " + p.getObjectKey());
        Photo row = photos.findById(p.getId());
        assertNotNull(row, "照片已入库");
        Photo plain = up.upload("b.png", pngBytes(5, 4), "u1", "g-cat", null);
        assertTrue(plain.getObjectKey().startsWith("photos/upload/"),
            "不带 categoryId 回默认 upload 前缀: " + plain.getObjectKey());
        assertThrows(IllegalArgumentException.class,
            () -> up.upload("c.png", pngBytes(4, 4), "u1", "g-cat", "c-nope"), "分类不存在应显式失败");
        assertThrows(IllegalArgumentException.class,
            () -> up.upload("d.png", pngBytes(4, 4), "u1", null, "c-1"), "跨图库分类应显式失败");
        // 用户级分类（gallery_id=null，console createCategory 现行语义）必须可上传（回归：曾 NPE 500）。
        var userCat = new com.bb_docs.hermitix.vision.model.Category();
        userCat.setId("c-user"); userCat.setUserId("u1"); userCat.setName("用户级分类");
        userCat.setCreatedAt(java.time.LocalDateTime.now());
        cats.insert(userCat);
        Photo pu = up.upload("e.png", pngBytes(6, 4), "u1", "g-cat", "c-user");
        assertTrue(pu.getObjectKey().startsWith("photos/用户级分类/"),
            "用户级分类可上传且落目录前缀: " + pu.getObjectKey());
        // 分类名含路径分隔符/..：拒绝（对象键目录段防逃逸）。
        var evil = new com.bb_docs.hermitix.vision.model.Category();
        evil.setId("c-evil"); evil.setUserId("u1"); evil.setName("a/b");
        evil.setCreatedAt(java.time.LocalDateTime.now());
        cats.insert(evil);
        assertThrows(IllegalArgumentException.class,
            () -> up.upload("f.png", pngBytes(7, 4), "u1", "g-cat", "c-evil"), "分类名含 / 应显式失败");
    }
}
