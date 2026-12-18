package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.StorageProfiles;
import com.bb_docs.hermitix.server.api.storage.StorageAccess;
import com.bb_docs.hermitix.server.api.storage.StorageProfileView;
import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionConvertService;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionStorage;
import com.bb_docs.hermitix.vision.service.VisionUploadService;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import javax.imageio.ImageIO;
import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.Connection;
import java.time.LocalDateTime;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第294轮·vision I/O 绑定路由批：相册存储绑定 → 真 I/O 路由（此前绑定仅元数据校验，I/O 零引用）。
 *
 * <p>口径：绑定决定<b>新写入</b>目标——未绑定=全局默认（现行为不变）；绑 S3 profile=该 profile 的
 * S3 客户端；绑 LOCAL=本地 FS 闸口（键纪律同该客户端）。photos 行记录写入时有效位置
 * （V12 storage_profile_id，空=全局默认）；读取/删除/移动/回收按行内 profile 解析；相册改绑不影响旧照片。
 *
 * <p>夹具：H2 真迁移（含 V12）+ 端点 handler（VisionAlbumOwnershipTest 同款）+ StorageProfiles SPI 桩：
 * LOCAL 形态=临时目录落盘替身（local_path 语义等价；storage-plugin LocalStorageAccess 本体由其自有测试覆盖），
 * S3 形态=bucket 对象记录替身（mock 口径）。全局存储用 degraded 实例——同时钉死「绑定路由不受全局降级阻断、
 * 未绑定 I/O 保持降级口径」两条语义。
 */
class VisionBindingRoutingTest {

    private VisionH2DataAccess data;
    private VisionTestRouter router;
    private PhotoMapper photos;

    @TempDir
    Path tempDir;

    private FakeLocal localAccess;
    private FakeS3 s3Access;
    private final Map<String, StorageAccess> fakeAccesses = new LinkedHashMap<>();
    private final Map<String, StorageProfileView> profileViews = new LinkedHashMap<>();
    /** 全局默认写入缝记录（构造期 writer；绑定上传不应触碰）。 */
    private final Map<String, byte[]> globalWritten = new HashMap<>();
    private VisionStorage storage;
    private StorageProfiles spi;

    @BeforeEach
    void setUp() throws Exception {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        photos = data.mapper(PhotoMapper.class);
        localAccess = new FakeLocal(tempDir.resolve("local-1"), "local-1");
        s3Access = new FakeS3("bucket-s3-1");
        fakeAccesses.put("local-1", localAccess);
        fakeAccesses.put("s3-1", s3Access);
        // LOCAL 形态视图=endpoint/bucket null（storage-plugin V4 后 LOCAL 配置的 SPI 视图形状）
        profileViews.put("local-1", new StorageProfileView("local-1", "LOCAL 配置", "global",
                null, null, null, null, true, true));
        profileViews.put("s3-1", new StorageProfileView("s3-1", "S3 配置", "global",
                "http://s3.example:9000", "http://s3.example:9000", "us-east-1", "bucket-s3-1", true, true));
        spi = stubSpi();
        // 全局存储=降级实例（全局 I/O 不可用口径）+ SPI——绑定路由应不受阻断
        storage = VisionStorage.degraded(VisionConfig.empty(), spi);
        router = newRouter(storage, spi);
    }

    @AfterEach
    void tearDown() {
        if (storage != null) {
            storage.close();
            storage = null;
        }
        data.close();
    }

    private VisionTestRouter newRouter(VisionStorage st, StorageProfiles stSpi) {
        VisionTestRouter rt = new VisionTestRouter();
        VisionEndpoints.register(rt, new VisionEndpoints.Ctx(
                data, VisionConfig.empty(), st, null,
                new VisionConvertService(data, st),
                new VisionUploadService(data, (k, b, t) -> globalWritten.put(k, b), 50_000_000L),
                new VisionTestAuthService(), null, stSpi));
        return rt;
    }

    private StorageProfiles stubSpi() {
        return new StorageProfiles() {
            @Override
            public Optional<StorageProfileView> find(String id) {
                return Optional.ofNullable(profileViews.get(id));
            }

            @Override
            public Optional<StorageProfileView> resolve(String pluginId) {
                return Optional.empty();
            }

            @Override
            public StorageAccess access(String pluginId, String profileId) {
                StorageAccess found = profileId == null ? null : fakeAccesses.get(profileId);
                if (found == null) {
                    throw new IllegalStateException("无可用存储配置: profile=" + profileId);
                }
                return found;
            }
        };
    }

    // ---------------------------------------------------------------- cases

    @Test
    @DisplayName("LOCAL 绑定相册→上传落 local_path+缩略图同址；读取回环；详情直链=本地端点 URL；trash 删除正确位置")
    void localBindingUploadReadAndTrashRoundTrip() throws Exception {
        String albumId = createAlbum("u1", "相册L", "local-1", "album/L");
        byte[] source = pngBytes(64, 48);
        Photo uploaded = uploadFile(albumId, "p1.png", source, "u1");

        Photo row = photos.findById(uploaded.getId());
        assertNotNull(row);
        assertEquals("local-1", row.getStorageProfileId(), "行内记录写入时绑定 profile");
        assertTrue(row.getObjectKey().startsWith("album/L/"), "对象键落相册前缀: " + row.getObjectKey());
        assertTrue(row.getObjectKey().endsWith("-p1.png"), "文件名保留: " + row.getObjectKey());

        // 对象落 local_path（临时目录夹具）
        Path objFile = localAccess.root.resolve(row.getObjectKey());
        assertTrue(Files.isRegularFile(objFile), "原图对象应落本地根: " + objFile);
        assertArrayEquals(source, Files.readAllBytes(objFile), "落盘字节=上传字节");
        assertNotNull(row.getThumbKey(), "可解码源应生成缩略图");
        Path thumbFile = localAccess.root.resolve(row.getThumbKey());
        assertTrue(Files.isRegularFile(thumbFile), "缩略图对象同存储落盘");

        // 全局缝与 S3 缝零触碰
        assertTrue(globalWritten.isEmpty(), "绑定上传不应触碰全局默认缝");
        assertTrue(s3Access.objects.isEmpty(), "绑定上传不应触碰 S3 profile");

        // 相册自动挂链
        HttpExchange albumPhotos = invokeGet(router, "/api/vision/albums/{id}/photos",
                Map.of("id", albumId), "u1");
        assertEquals(200, ((VisionTestExchange.CapturedResponse) albumPhotos.response()).status());
        @SuppressWarnings("unchecked")
        List<Photo> linked = (List<Photo>) ((VisionTestExchange.CapturedResponse) albumPhotos.response()).body();
        assertTrue(linked.stream().anyMatch(p -> p.getId().equals(uploaded.getId())), "照片应自动挂入相册");

        // 读取回环：thumb/original 经行内 profile 路由回本地存储
        VisionTestExchange.CapturedResponse thumb = (VisionTestExchange.CapturedResponse)
                invokeGet(router, "/api/vision/photo/{id}/thumb", Map.of("id", uploaded.getId()), "u1").response();
        assertEquals(200, thumb.status());
        assertArrayEquals(Files.readAllBytes(thumbFile), (byte[]) thumb.body(), "thumb 字节=本地缩略图对象");
        VisionTestExchange.CapturedResponse original = (VisionTestExchange.CapturedResponse)
                invokeGet(router, "/api/vision/photo/{id}/original", Map.of("id", uploaded.getId()), "u1").response();
        assertEquals(200, original.status());
        assertArrayEquals(source, (byte[]) original.body(), "原图回环一致");

        // 详情直链按行内 profile 分发：LOCAL=本地读取端点 URL（admin 会话语义披露）
        @SuppressWarnings("unchecked")
        Map<String, Object> detail = (Map<String, Object>) ((VisionTestExchange.CapturedResponse)
                invokeGet(router, "/api/vision/photo/{id}", Map.of("id", uploaded.getId()), "u1").response()).body();
        String url = (String) detail.get("url");
        assertNotNull(url, "详情应带直链字段");
        assertTrue(url.contains("/api/storage/local/object?profileId=local-1"), "LOCAL 直链=本地读取端点: " + url);

        // trash：软删→彻底删——对象删除落在绑定存储的正确位置
        VisionTestExchange.CapturedResponse soft = (VisionTestExchange.CapturedResponse)
                invoke(router, "DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", uploaded.getId()), null, "u1").response();
        assertEquals(200, soft.status(), "软删进回收站");
        assertTrue(Files.isRegularFile(objFile), "软删不触碰对象（还原前提）");
        VisionTestExchange.CapturedResponse purge = (VisionTestExchange.CapturedResponse)
                invoke(router, "DELETE", "/api/vision/trash/{photoId}", Map.of("photoId", uploaded.getId()), null, "u1").response();
        assertEquals(204, purge.status());
        assertFalse(Files.exists(objFile), "彻底删应删除绑定存储中的原图");
        assertFalse(Files.exists(thumbFile), "彻底删应删除绑定存储中的缩略图");
        assertNull(photos.findById(uploaded.getId()), "行应已删除");
    }

    @Test
    @DisplayName("S3 绑定→上传落该 profile bucket；convert 派生对象同 bucket 且派生行继承 profile")
    void s3BindingUploadAndConvertRouting() throws Exception {
        String albumId = createAlbum("u1", "相册S", "s3-1", null);
        Photo uploaded = uploadFile(albumId, "p2.png", pngBytes(80, 60), "u1");
        Photo row = photos.findById(uploaded.getId());
        assertEquals("s3-1", row.getStorageProfileId());
        assertTrue(row.getObjectKey().startsWith("album/" + albumId + "/"),
                "无前缀绑定回落 album/<id>/ 默认前缀: " + row.getObjectKey());
        assertTrue(s3Access.objects.containsKey(row.getObjectKey()), "对象应落绑定 bucket");
        assertTrue(localAccess.writtenKeys.isEmpty(), "LOCAL 存储零触碰");

        // convert：派生对象写回同一绑定 bucket；派生行继承 storage_profile_id
        VisionTestExchange.CapturedResponse converted = (VisionTestExchange.CapturedResponse)
                invoke(router, "POST", "/api/vision/photo/{id}/convert", Map.of("id", uploaded.getId()),
                        "{\"format\":\"jpg\"}", "u1").response();
        assertEquals(200, converted.status());
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) converted.body();
        Photo derived = (Photo) body.get("photo");
        assertNotNull(derived);
        assertEquals("s3-1", derived.getStorageProfileId(), "派生行继承源行 profile");
        assertTrue(derived.getObjectKey().endsWith("-conv.jpg"), "派生键命名: " + derived.getObjectKey());
        assertTrue(s3Access.objects.containsKey(derived.getObjectKey()), "派生对象应落绑定 bucket");
        assertNotNull(photos.findById(derived.getId()));

        // 读取回环经 S3 缝
        VisionTestExchange.CapturedResponse original = (VisionTestExchange.CapturedResponse)
                invokeGet(router, "/api/vision/photo/{id}/original", Map.of("id", uploaded.getId()), "u1").response();
        assertEquals(200, original.status());
        assertArrayEquals(pngBytes(80, 60), (byte[]) original.body());

        // 详情直链：S3=presign 直链口径
        @SuppressWarnings("unchecked")
        Map<String, Object> detail = (Map<String, Object>) ((VisionTestExchange.CapturedResponse)
                invokeGet(router, "/api/vision/photo/{id}", Map.of("id", uploaded.getId()), "u1").response()).body();
        String url = (String) detail.get("url");
        assertTrue(url != null && url.contains("bucket-s3-1") && url.contains("X-Amz-Signature"),
                "S3 直链=presign 口径: " + url);
    }

    @Test
    @DisplayName("未绑定→全局默认缝（行 profile 空）；未绑定相册同样回落全局")
    void unboundGoesGlobalDefault() throws Exception {
        VisionUploadService svc = new VisionUploadService(data, (k, b, t) -> globalWritten.put(k, b), 50_000_000L);
        // 无相册目标 → 全局默认缝 + 行 profile 空
        Photo plain = svc.upload("u.png", pngBytes(8, 8), "u1", null, null, (k, b, t) -> globalWritten.put(k, b), null);
        Photo plainRow = photos.findById(plain.getId());
        assertNull(plainRow.getStorageProfileId(), "未绑定行 profile 应为空（全局默认）");
        assertTrue(plain.getObjectKey().startsWith("photos/upload/"), "既有 upload 前缀不变: " + plain.getObjectKey());
        assertTrue(globalWritten.containsKey(plain.getObjectKey()), "全局缝收到原图");
        assertTrue(globalWritten.containsKey(plain.getThumbKey()), "全局缝收到缩略图");

        // 相册存在但未绑定 → 仍全局默认（行 profile 空 + 自动挂链）
        String albumId = createAlbum("u1", "相册U", null, null);
        Photo bound = svc.upload("v.png", pngBytes(10, 8), "u1", null, null, (k, b, t) -> globalWritten.put(k, b),
                new VisionUploadService.AlbumTarget(albumId, null, null));
        Photo boundRow = photos.findById(bound.getId());
        assertNull(boundRow.getStorageProfileId(), "未绑定相册的行 profile 应为空");
        assertTrue(globalWritten.containsKey(bound.getObjectKey()), "未绑定相册上传走全局缝");
        assertTrue(localAccess.writtenKeys.isEmpty() && s3Access.objects.isEmpty(), "绑定存储零触碰");
    }

    @Test
    @DisplayName("改绑不影响旧照片：旧照片读写删仍按行内旧 profile；新上传按新绑定路由")
    void rebindKeepsOldPhotoLocation() throws Exception {
        String albumId = createAlbum("u1", "相册R", "local-1", "album/R");
        Photo old = uploadFile(albumId, "old.png", pngBytes(16, 16), "u1");
        Photo oldRow = photos.findById(old.getId());
        assertEquals("local-1", oldRow.getStorageProfileId());
        Path oldFile = localAccess.root.resolve(oldRow.getObjectKey());
        assertTrue(Files.isRegularFile(oldFile));

        // 改绑 s3-1（PUT 全量替换语义）
        VisionTestExchange.CapturedResponse rebind = (VisionTestExchange.CapturedResponse)
                invoke(router, "PUT", "/api/vision/albums/{id}", Map.of("id", albumId),
                        "{\"name\":\"相册R\",\"storageProfileId\":\"s3-1\",\"storagePrefix\":\"album/R2\"}", "u1").response();
        assertEquals(200, rebind.status());
        assertEquals("s3-1", data.mapper(com.bb_docs.hermitix.vision.mapper.AlbumMapper.class)
                .findById(albumId).getStorageProfileId());

        // 新上传按新绑定路由
        Photo fresh = uploadFile(albumId, "new.png", pngBytes(24, 24), "u1");
        Photo freshRow = photos.findById(fresh.getId());
        assertEquals("s3-1", freshRow.getStorageProfileId(), "改绑后新照片按新绑定");
        assertTrue(s3Access.objects.containsKey(freshRow.getObjectKey()), "新对象落新绑定 bucket");

        // 旧照片位置不变：行 profile 仍 local-1；文件仍在旧位置；S3 缝无旧照片键
        Photo oldAfter = photos.findById(old.getId());
        assertEquals("local-1", oldAfter.getStorageProfileId(), "旧照片行 profile 不随改绑变化");
        assertTrue(Files.isRegularFile(oldFile), "旧照片对象仍在旧位置");
        assertTrue(s3Access.objects.keySet().stream().noneMatch(k -> k.contains("old.png")),
                "S3 缝不应出现旧照片键");

        // 旧照片读取仍路由旧存储
        VisionTestExchange.CapturedResponse thumb = (VisionTestExchange.CapturedResponse)
                invokeGet(router, "/api/vision/photo/{id}/thumb", Map.of("id", old.getId()), "u1").response();
        assertEquals(200, thumb.status(), "旧照片读取回环（旧存储）");

        // 彻底删旧照片 → 只删旧存储位置；新照片不受影响
        invoke(router, "DELETE", "/api/vision/photo/{photoId}", Map.of("photoId", old.getId()), null, "u1");
        invoke(router, "DELETE", "/api/vision/trash/{photoId}", Map.of("photoId", old.getId()), null, "u1");
        assertFalse(Files.exists(oldFile), "旧照片对象应自旧位置删除");
        assertTrue(s3Access.objects.containsKey(freshRow.getObjectKey()), "新照片对象不受影响");
        Photo freshAfter = photos.findById(fresh.getId());
        assertNotNull(freshAfter, "新照片行不受影响");
        assertEquals("s3-1", freshAfter.getStorageProfileId(), "新照片行 profile 保持新绑定");
    }

    @Test
    @DisplayName("degraded 口径保持：全局降级时未绑定上传 502；绑定上传不受阻断；无 SPI 时绑定 I/O 显式失败")
    void degradedSemanticsPreserved() throws Exception {
        // 未绑定上传（全局降级）→ 502 EXTERNAL（现降级口径）
        ApiException unbound = assertThrows(ApiException.class, () ->
                uploadFile(null, "x.png", pngBytes(8, 8), "u1"));
        assertEquals(ErrorCode.EXTERNAL, unbound.code());
        assertEquals(502, unbound.httpStatus());

        // 绑定上传不受全局降级阻断（SPI 可用）
        String albumId = createAlbum("u1", "相册D", "local-1", "album/D");
        Photo bound = uploadFile(albumId, "d.png", pngBytes(12, 12), "u1");
        assertTrue(Files.isRegularFile(localAccess.root.resolve(photos.findById(bound.getId()).getObjectKey())),
                "全局降级下绑定上传仍工作");

        // 无 SPI（storage-plugin 缺席）时绑定行 I/O 显式 EXTERNAL——不静默回落全局
        GalleryMapper gm = data.mapper(GalleryMapper.class);
        Gallery gallery = new Gallery();
        gallery.setId("g-nospi");
        gallery.setOwnerId("u1");
        gallery.setName("无SPI图库");
        gallery.setPrefix("photos/");
        gallery.setCreatedAt(LocalDateTime.now());
        gm.insert(gallery);
        gm.insertMember("g-nospi", "u1", "owner");
        Photo boundRow = new Photo();
        boundRow.setId("nospi-1");
        boundRow.setUserId("u1");
        boundRow.setObjectKey("album/nospi/a.png");
        boundRow.setGalleryId("g-nospi");
        boundRow.setStorageProfileId("local-1");
        boundRow.setCreatedAt(LocalDateTime.now());
        photos.insert(boundRow);

        VisionTestRouter noSpiRouter = newRouter(VisionStorage.degraded(VisionConfig.empty()), null);
        ApiException missingSpi = assertThrows(ApiException.class, () ->
                invokeGet(noSpiRouter, "/api/vision/photo/{id}/thumb", Map.of("id", "nospi-1"), "u1"));
        assertEquals(ErrorCode.EXTERNAL, missingSpi.code(), "无 SPI 绑定读取应显式失败");
    }

    @Test
    @DisplayName("绑定存储内移动：原图+缩略图随迁同存储；行 profile 不变")
    void moveWithinBoundStorage() throws Exception {
        String albumId = createAlbum("u1", "相册M", "local-1", "album/M");
        Photo p = uploadFile(albumId, "mv.png", pngBytes(16, 16), "u1");
        Photo row = photos.findById(p.getId());
        Path oldFile = localAccess.root.resolve(row.getObjectKey());
        Path oldThumb = localAccess.root.resolve(row.getThumbKey());
        assertTrue(Files.isRegularFile(oldFile));

        // 建用户级分类并移动
        VisionTestExchange.CapturedResponse cat = (VisionTestExchange.CapturedResponse)
                invoke(router, "POST", "/api/vision/categories", Map.of(), "{\"name\":\"mv-cat\"}", "u1").response();
        assertEquals(200, cat.status());
        VisionTestExchange.CapturedResponse moved = (VisionTestExchange.CapturedResponse)
                invoke(router, "POST", "/api/vision/photo/{photoId}/move", Map.of("photoId", p.getId()),
                        "{\"categoryName\":\"mv-cat\"}", "u1").response();
        assertEquals(200, moved.status());

        Photo after = photos.findById(p.getId());
        assertEquals("local-1", after.getStorageProfileId(), "移动不改行 profile（存储内 move）");
        assertTrue(after.getObjectKey().startsWith("photos/mv-cat/"), "目标目录键: " + after.getObjectKey());
        assertFalse(Files.exists(oldFile), "旧位置对象应已迁走");
        assertTrue(Files.isRegularFile(localAccess.root.resolve(after.getObjectKey())),
                "新位置对象落绑定存储");
        assertEquals(after.getObjectKey() + ".thumb.jpg", after.getThumbKey(), "缩略图键随迁");
        assertFalse(Files.exists(oldThumb), "旧缩略图应已迁走");
        assertTrue(Files.isRegularFile(localAccess.root.resolve(after.getThumbKey())), "新缩略图落绑定存储");
    }

    @Test
    @DisplayName("V12 迁移：storage_profile_id 列存在且可写读；Flyway 历史含版本 12；重复 migrate 幂等（应用 0 条）")
    void migrationV12AppliedAndIdempotent() throws Exception {
        // 列存在
        try (Connection conn = data.dataSource().getConnection();
             var rs = conn.getMetaData().getColumns(null, null, "VISION_PHOTO", null)) {
            Set<String> cols = new HashSet<>();
            while (rs.next()) {
                cols.add(rs.getString("COLUMN_NAME"));
            }
            assertTrue(cols.contains("STORAGE_PROFILE_ID"), "storage_profile_id 列存在");
        }
        // 行级写读回环（插入含 profile 值的行）
        Photo row = new Photo();
        row.setId("mig-1");
        row.setUserId("u1");
        row.setObjectKey("album/mig/a.png");
        row.setStorageProfileId("local-1");
        row.setCreatedAt(LocalDateTime.now());
        photos.insert(row);
        assertEquals("local-1", photos.findById("mig-1").getStorageProfileId(), "profile 值写读回环");

        // Flyway 历史含 V12 恰一条
        try (Connection conn = data.dataSource().getConnection();
             var stmt = conn.createStatement();
             var rs = stmt.executeQuery("SELECT COUNT(*) FROM \"" + VisionH2DataAccess.HISTORY_TABLE +
                     "\" WHERE \"version\" = '12'")) {
            assertTrue(rs.next());
            assertEquals(1, rs.getInt(1), "Flyway 历史含 V12");
        }

        // 重复 migrate：幂等（不抛异常；历史仍恰一条 V12；列仍在）
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        try (Connection conn = data.dataSource().getConnection();
             var stmt = conn.createStatement();
             var rs = stmt.executeQuery("SELECT COUNT(*) FROM \"" + VisionH2DataAccess.HISTORY_TABLE +
                     "\" WHERE \"version\" = '12'")) {
            assertTrue(rs.next());
            assertEquals(1, rs.getInt(1), "重复 migrate 不重复应用 V12");
        }
        assertEquals("local-1", photos.findById("mig-1").getStorageProfileId(), "重复 migrate 后数据不变");
    }

    // ---------------------------------------------------------------- helpers

    /** 生成真实 PNG（测试源字节）。 */
    static byte[] pngBytes(int w, int h) throws Exception {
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

    private String createAlbum(String userId, String name, String profileId, String prefix) throws Exception {
        StringBuilder body = new StringBuilder("{\"name\":\"" + name + "\"");
        if (profileId != null) {
            body.append(",\"storageProfileId\":\"").append(profileId).append("\"");
        }
        if (prefix != null) {
            body.append(",\"storagePrefix\":\"").append(prefix).append("\"");
        }
        body.append("}");
        VisionTestExchange.CapturedResponse response = (VisionTestExchange.CapturedResponse)
                invoke(router, "POST", "/api/vision/albums", Map.of(), body.toString(), userId).response();
        assertEquals(200, response.status(), "建相册应成功: " + response.body());
        Album created = (Album) response.body();
        assertNotNull(created.getId());
        return created.getId();
    }

    private Photo uploadFile(String albumId, String filename, byte[] body, String userId) throws Exception {
        String query = "filename=" + filename + (albumId == null ? "" : "&albumId=" + albumId);
        VisionTestExchange exchange = new VisionTestExchange("POST", "/api/vision/upload", query, Map.of(), body);
        exchange.attr(VisionGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        router.route("POST", "/api/vision/upload").handler().handle(exchange);
        VisionTestExchange.CapturedResponse response = (VisionTestExchange.CapturedResponse) exchange.response();
        assertEquals(200, response.status(), "上传应成功: " + String.valueOf(response.body()));
        return (Photo) response.body();
    }

    private HttpExchange invoke(VisionTestRouter rt, String method, String path, Map<String, String> pathVars,
                                String body, String userId) throws Exception {
        VisionTestRouter.Route route = rt.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        VisionTestExchange exchange = new VisionTestExchange(method, path, pathVars, body);
        exchange.attr(VisionGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private HttpExchange invokeGet(VisionTestRouter rt, String path, Map<String, String> pathVars, String userId)
            throws Exception {
        return invoke(rt, "GET", path, pathVars, null, userId);
    }

    // ---------------------------------------------------------------- 存储替身

    /** LOCAL 形态替身：临时目录落盘（local_path 语义等价；键纪律子集=根包含+白名单键）。 */
    static final class FakeLocal implements StorageAccess {
        final Path root;
        final String profileId;
        final Set<String> writtenKeys = new LinkedHashSet<>();

        FakeLocal(Path root, String profileId) throws Exception {
            this.root = root;
            this.profileId = profileId;
            Files.createDirectories(root);
        }

        @Override public String bucket() { return null; }

        @Override public String publicEndpoint() { return "http://localhost:8080"; }

        @Override public String presignGet(String key, long ttlSeconds) {
            return "http://localhost:8080/api/storage/local/object?profileId=" + profileId
                    + "&key=" + URLEncoder.encode(key, StandardCharsets.UTF_8);
        }

        @Override public String presignPut(String key, long ttlSeconds) {
            throw new IllegalStateException("LOCAL 不支持预签名直传");
        }

        @Override public void put(String key, byte[] content, String contentType) {
            Path target = root.resolve(key).normalize();
            if (!target.startsWith(root)) {
                throw new IllegalArgumentException("键逃逸根目录: " + key);
            }
            try {
                if (target.getParent() != null) {
                    Files.createDirectories(target.getParent());
                }
                Files.write(target, content);
                writtenKeys.add(key);
            } catch (Exception failure) {
                throw new IllegalStateException("本地写入失败: " + failure.getMessage(), failure);
            }
        }

        @Override public byte[] get(String key) {
            Path target = root.resolve(key).normalize();
            if (!Files.isRegularFile(target)) {
                throw new IllegalStateException("对象不存在: " + key);
            }
            try {
                return Files.readAllBytes(target);
            } catch (Exception failure) {
                throw new IllegalStateException("本地读取失败: " + failure.getMessage(), failure);
            }
        }

        @Override public boolean exists(String key) {
            return Files.isRegularFile(root.resolve(key).normalize());
        }

        @Override public void delete(String key) {
            try {
                Files.deleteIfExists(root.resolve(key).normalize());
            } catch (Exception failure) {
                throw new IllegalStateException("本地删除失败: " + failure.getMessage(), failure);
            }
        }

        @Override public void close() {
            // 无客户端资源
        }
    }

    /** S3 形态替身：bucket 对象记录（mock 口径）。 */
    static final class FakeS3 implements StorageAccess {
        final String bucket;
        final Map<String, byte[]> objects = new LinkedHashMap<>();

        FakeS3(String bucket) {
            this.bucket = bucket;
        }

        @Override public String bucket() { return bucket; }

        @Override public String publicEndpoint() { return "http://s3.example:9000"; }

        @Override public String presignGet(String key, long ttlSeconds) {
            return "https://s3.example.invalid/" + bucket + "/" + key + "?X-Amz-Signature=fake";
        }

        @Override public String presignPut(String key, long ttlSeconds) {
            return "https://s3.example.invalid/" + bucket + "/" + key + "?X-Amz-Signature=put";
        }

        @Override public void put(String key, byte[] content, String contentType) {
            objects.put(key, content);
        }

        @Override public byte[] get(String key) {
            byte[] data = objects.get(key);
            if (data == null) {
                throw new IllegalStateException("对象不存在: " + key);
            }
            return data;
        }

        @Override public boolean exists(String key) {
            return objects.containsKey(key);
        }

        @Override public void delete(String key) {
            objects.remove(key);
        }

        @Override public void close() {
            // 无客户端资源
        }
    }
}
