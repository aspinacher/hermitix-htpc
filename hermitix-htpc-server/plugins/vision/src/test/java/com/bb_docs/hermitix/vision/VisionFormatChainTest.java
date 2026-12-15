package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionConvertService;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import com.bb_docs.hermitix.vision.service.VisionUploadService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import software.amazon.awssdk.services.s3.model.S3Object;

import javax.imageio.ImageIO;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Base64;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * VIS-15 格式链路（P1b 批 + 裁决批）：上传/扫描白名单对齐（heif 双入口一致）、扫描派生对象排除
 * （*.preview.jpg 防幻影照片）、TwelveMonkeys WebP 真实解码链路（上传缩略图 + 转换源 +
 * 扫描 thumb_key 回填）、AVIF/JXL 裁决落地（2026-12-16 主会话已定：白名单拒绝边界翻转为
 * store-only 接受——入库 + 无服务端缩略图/宽高/转换，thumb-source 客户端预览登记链）、
 * HEIC 宽高零依赖探测（HeifDirectory ispe 链路，合成最小 HEIC 容器级夹具）。
 * H2 真迁移 V1~V11（Flyway history 全 success）；webp fixture=cwebp 生成的 8x6 有损真实字节
 * （base64 内嵌 84B，运行期不依赖外部工具）。
 */
class VisionFormatChainTest {

    /** 8x6 有损 WebP（cwebp -q 75 生成，84 字节；RIFF/WEBP/VP8 真实结构） */
    private static final byte[] WEBP_8X6 = Base64.getDecoder().decode(
            "UklGRkwAAABXRUJQVlA4IEAAAADQAQCdASoIAAYAAgA0JbACdAD0Ma4oAAD+99g49acyOsX08imM4dfAE3beWsHZd//lyiuH/yyfDnD/b//HWHgA");

    /** HEIC 占位字节（ftyp 头模拟，同 VisionUploadThumbTest 先例；不可解码） */
    private static final byte[] FAKE_HEIC = {0x00, 0x00, 0x00, 0x18, 0x66, 0x74, 0x79, 0x70};

    /** AVIF 占位字节（ftyp+avif 品牌头模拟；不可解码；与 FAKE_HEIC 字节不同——避免内容哈希幂等去重互撞） */
    private static final byte[] FAKE_AVIF = {0x00, 0x00, 0x00, 0x20, 0x66, 0x74, 0x79, 0x70, 0x61, 0x76, 0x69, 0x66};

    /** JXL 占位字节（codestream 签名 FF0A 模拟；不可解码；metadata-extractor 无 JXL handler） */
    private static final byte[] FAKE_JXL = {(byte) 0xFF, 0x0A, 0x00, 0x01};

    /** 合成最小 HEIC（326B）：ftyp(heic/mif1) + meta{hdlr pict, pitm, iloc, iinf(hvc1),
     * iprp{ipco{ispe 64x48, pixi}, colr, ipma}} + mdat 占位。容器级结构夹具（验证
     * HeifDirectory ispe 宽高链路）；非真机 HEIC——本机无真实样本（ffmpeg 无 heic muxer），
     * 真机实地验证保持待验证。字节来源：vis-p1b 批 t.avif（真实最小 AVIF）ftyp 品牌与
     * item type 定向替换（heic/mif1 + hvc1），ispe 64x48 原样。 */
    private static final byte[] HEIC_64X48 = Base64.getDecoder().decode(
            "AAAAIGZ0eXBoZWljAAAAAGhlaWNtaWYxbWlhZk1BMUIAAAD5bWV0YQAAAAAAAAAvaGRscgAA" +
            "AAAAAAAAcGljdAAAAAAAAAAAAAAAAFBpY3R1cmVIYW5kbGVyAAAAAA5waXRtAAAAAAABAAAA" +
            "Hmlsb2MAAAAARAAAAQABAAAAAQAAASEAAAAlAAAAKGlpbmYAAAAAAAEAAAAaaW5mZQIAAAAA" +
            "AQAAaHZjMUNvbG9yAAAAAGppcHJwAAAAS2lwY28AAAAUaXNwZQAAAAAAAABAAAAAMAAAABBw" +
            "aXhpAAAAAAMICAgAAAAMYXYxQ4EADAAAAAATY29scm5jbHgAAgACAAIAAAAAF2lwbWEAAAAA" +
            "AAAAAQABBAECgwQAAAAtbWRhdAoLAgAABVV/vGr5AEAyFhAAl4AQQIIAABAAKNNvtsiiQyuK" +
            "vJA=");

    private VisionH2DataAccess data;
    private PhotoMapper photos;
    private Map<String, byte[]> written;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        photos = data.mapper(PhotoMapper.class);
        written = new HashMap<>();
    }

    private static List<S3Object> objects(String... keys) {
        List<S3Object> out = new ArrayList<>();
        Instant taken = Instant.parse("2026-05-01T10:00:00Z");
        for (String k : keys) {
            out.add(S3Object.builder().key(k).size(2048L).lastModified(taken).build());
        }
        return out;
    }

    private String gid() {
        return data.mapper(GalleryMapper.class).findDefault("u1").getId();
    }

    @Test
    @DisplayName("白名单对齐：扫描收录 .heif（此前扫描侧缺 heif，上传收而扫描跳）")
    void scanIngestsHeif() {
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> objects("photos/cam/IMG_0001.heif"),
                key -> new ByteArrayInputStream(FAKE_HEIC));
        VisionScanService.Result r = scan.scan(null, "u1");
        assertEquals(1, r.added(), ".heif 应被扫描收录（与上传白名单对齐）");
        assertEquals(1, photos.count());
        Photo row = photos.timeline(gid(), null, 10, 0).get(0);
        assertEquals("heif", row.getFormat());
    }

    @Test
    @DisplayName("派生对象排除：扫描不入库 *.preview.jpg / *.thumb.jpg（防幻影照片）")
    void scanExcludesDerivedObjects() {
        String base = "photos/cam/IMG_0001.heic";
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> objects(base, base + ".preview.jpg", base + ".thumb.jpg"),
                key -> new ByteArrayInputStream(FAKE_HEIC));
        VisionScanService.Result r = scan.scan(null, "u1");
        assertEquals(1, r.added(), "仅原图入库；preview/thumb 派生对象排除");
        assertEquals(2, r.skipped(), "两个派生对象计入跳过");
        assertEquals(1, photos.count(), "无幻影照片行（预览 JPEG 哈希≠原图，去重拦不住，须扫描侧排除）");
        Photo row = photos.timeline(gid(), null, 10, 0).get(0);
        assertEquals(base, row.getObjectKey());
    }

    @Test
    @DisplayName("WebP 上传链路：TwelveMonkeys 真实解码 → 缩略图生成 + 宽高落库")
    void webpUploadGeneratesThumb() {
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        Photo p = up.upload("web/shot.webp", WEBP_8X6, "u1", null);
        assertEquals("webp", p.getFormat());
        assertEquals(8, p.getWidth(), "webp 宽高应可解析（EXIF 回退 ImageIO 解码）");
        assertEquals(6, p.getHeight());
        assertNotNull(p.getThumbKey(), "TwelveMonkeys webp 解码应生成缩略图");
        byte[] thumb = written.get(p.getThumbKey());
        assertNotNull(thumb, "缩略图对象应已写出");
        BufferedImage decoded;
        try {
            decoded = ImageIO.read(new ByteArrayInputStream(thumb));
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
        assertNotNull(decoded, "缩略图应为可解码 JPEG");
        assertEquals(8, decoded.getWidth(), "8x6 小于 512 上限 → 原尺寸编码");
    }

    @Test
    @DisplayName("WebP 转换源：扫描入库 + thumb_key 回填 + webp → jpg 转换可用（纠「webp 源待 ffmpeg」旧记载）")
    void webpSourceScansConvertsAndBackfillsThumb() {
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> objects("photos/web/shot.webp"),
                key -> new ByteArrayInputStream(WEBP_8X6),
                (k, b, t) -> written.put(k, b));
        VisionScanService.Result r = scan.scan(null, "u1");
        assertEquals(1, r.added());
        Photo src = photos.timeline(gid(), null, 10, 0).get(0);
        assertEquals("webp", src.getFormat());
        assertNotNull(src.getThumbKey(), "TwelveMonkeys 扩展解码覆盖后扫描应回填 thumb_key");

        VisionConvertService convert = new VisionConvertService(photos,
                k -> new ByteArrayInputStream(WEBP_8X6),
                (k, b, t) -> written.put(k, b));
        VisionConvertService.Result c = convert.convert(src, "jpg", null, null, null);
        assertFalse(c.reused());
        assertEquals("photos/web/shot-conv.jpg", c.photo().getObjectKey());
        assertEquals("jpg", c.photo().getFormat());
        assertEquals(8, c.photo().getWidth());
        BufferedImage out;
        try {
            out = ImageIO.read(new ByteArrayInputStream(written.get(c.photo().getObjectKey())));
        } catch (Exception failure) {
            throw new IllegalStateException(failure);
        }
        assertNotNull(out, "webp 源转换产物应为可解码 JPEG");
        assertEquals(8, out.getWidth());
    }

    @Test
    @DisplayName("VIS-15 裁决落地：.avif/.jxl 上传收录——store-only（入库、无缩略图、无宽高）；真不支持扩展仍显式拒绝")
    void avifJxlAcceptedStoreOnly() {
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        Photo heif = up.upload("cam.heif", FAKE_HEIC, "u1", null);
        assertEquals("heif", heif.getFormat());
        assertNull(heif.getThumbKey(), "heif 服务端不可解码 → 无缩略图（客户端 thumb-source 预览链路）");
        Photo avif = up.upload("x.avif", FAKE_AVIF, "u1", null);
        assertEquals("avif", avif.getFormat(), "avif 应收录进白名单（VIS-15 裁决 2026-12-16）");
        assertNull(avif.getThumbKey(), "avif store-only：无服务端缩略图");
        assertNull(avif.getWidth(), "avif store-only：无服务端宽高（AVIF 走 QuickTime 路径，ispe 不解析）");
        assertNull(avif.getHeight(), "avif store-only：无服务端宽高");
        Photo jxl = up.upload("x.jxl", FAKE_JXL, "u1", null);
        assertEquals("jxl", jxl.getFormat(), "jxl 应收录进白名单（VIS-15 裁决 2026-12-16）");
        assertNull(jxl.getThumbKey(), "jxl store-only：无服务端缩略图");
        assertNull(jxl.getWidth(), "jxl store-only：无服务端宽高（JXL 无 handler）");
        assertNull(jxl.getHeight(), "jxl store-only：无服务端宽高");
        assertEquals(3, photos.count(), "三种上传均应入库");
        // 拒绝边界仍在：真不支持的扩展显式拒绝（白名单不是橡皮图章）
        IllegalArgumentException svg = assertThrows(IllegalArgumentException.class,
                () -> up.upload("x.svg", FAKE_HEIC, "u1", null));
        assertTrue(svg.getMessage().contains("svg"), "拒绝消息应点名扩展名: " + svg.getMessage());
        assertEquals(3, photos.count(), "被拒上传不得产生照片行");
    }

    @Test
    @DisplayName("扫描白名单对齐：.avif/.jxl 扫描收录——store-only（format=扩展名入库；带 writer 亦无缩略图）")
    void scanIngestsAvifJxlStoreOnly() {
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> objects("photos/cam/IMG_0001.avif", "photos/cam/IMG_0002.jxl"),
                key -> new ByteArrayInputStream(key.endsWith(".jxl") ? FAKE_JXL : FAKE_AVIF),
                (k, b, t) -> written.put(k, b));
        VisionScanService.Result r = scan.scan(null, "u1");
        assertEquals(2, r.added(), ".avif/.jxl 应被扫描收录（与上传白名单对齐，HEIC 先例）");
        assertEquals(2, photos.count());
        Map<String, Photo> byKey = new HashMap<>();
        for (Photo row : photos.timeline(gid(), null, 10, 0)) {
            byKey.put(row.getObjectKey(), row);
        }
        Photo avif = byKey.get("photos/cam/IMG_0001.avif");
        Photo jxl = byKey.get("photos/cam/IMG_0002.jxl");
        assertNotNull(avif, ".avif 应入库");
        assertNotNull(jxl, ".jxl 应入库");
        assertEquals("avif", avif.getFormat());
        assertEquals("jxl", jxl.getFormat());
        assertNull(avif.getThumbKey(), "avif store-only：扫描路径亦无缩略图");
        assertNull(jxl.getThumbKey(), "jxl store-only：扫描路径亦无缩略图");
        assertTrue(written.isEmpty(), "store-only：扫描不得写出任何缩略图对象");
    }

    @Test
    @DisplayName("HEIC 宽高零依赖探测：合成最小 HEIC → HeifDirectory ispe 宽高落库；仍无缩略图（store-only）")
    void heicWidthHeightFromHeifContainer() {
        VisionUploadService up = new VisionUploadService(data, (k, b, t) -> written.put(k, b), 50_000_000L);
        Photo p = up.upload("iphone.heic", HEIC_64X48, "u1", null);
        assertEquals("heic", p.getFormat());
        assertEquals(64, p.getWidth(), "HeifDirectory ispe 宽应被 ExifMeta 拾取（零依赖回退，vis-p1b 待验证项 2）");
        assertEquals(48, p.getHeight());
        assertNull(p.getThumbKey(), "HEIC 仍服务端不可解码 → 无缩略图（thumb-source 预览链路不变）");
    }
}
