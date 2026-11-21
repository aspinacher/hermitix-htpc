package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.io.ByteArrayInputStream;
import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** VI-3：相册 CRUD + 照片归属（H2 真实迁移）。 */
class VisionAlbumTest {

    private VisionH2DataAccess data;
    private String photoId;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.vision.mapper.VisionMappers.all());
        VisionScanService scan = new VisionScanService(
                com.bb_docs.hermitix.vision.service.VisionConfig.empty(), data,
                (prefix, limit) -> VisionScanServiceTest.objects("photos/2026/05/IMG_0001.jpg"),
                key -> new ByteArrayInputStream(new byte[0]));
        scan.scan(null, "u1");
        photoId = data.mapper(PhotoMapper.class).timeline(gid(), null, 10, 0).get(0).getId();
    }


    @Test
    @DisplayName("相册：创建/归属照片/列表照片/移除/删除")
    void albumLifecycle() {
        AlbumMapper albums = data.mapper(AlbumMapper.class);
        Album a = new Album();
        a.setId(UUID.randomUUID().toString());
        a.setUserId("u1");
        a.setName("相册A");
        a.setCreatedAt(LocalDateTime.now());
        albums.insert(a);

        albums.insertPhoto(UUID.randomUUID().toString(), a.getId(), photoId);
        List<Photo> photos = albums.listPhotos(a.getId());
        assertEquals(1, photos.size());
        assertEquals(photoId, photos.get(0).getId());

        albums.deletePhoto(a.getId(), photoId);
        assertEquals(0, albums.listPhotos(a.getId()).size());

        albums.insertPhoto(UUID.randomUUID().toString(), a.getId(), photoId);
        albums.deletePhotos(a.getId());
        albums.delete(a.getId());
        assertNull(albums.findById(a.getId()));
    }

    /** v2：扫描自动创建的默认图库 id（图库作用域查询用） */
    private String gid() {
        return data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId();
    }
}
