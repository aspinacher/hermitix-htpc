package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.AnnotationMapper;
import com.bb_docs.hermitix.vision.mapper.CategoryMapper;
import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.TagMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Annotation;
import com.bb_docs.hermitix.vision.model.Category;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.model.Tag;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 自审轮 231：删库级联（deleteGallery 的 DB 层序列）此前无任何测试覆盖。 */
class VisionGalleryDeleteTest {

    private VisionH2DataAccess data;
    private GalleryMapper galleries;
    private PhotoMapper photos;
    private CategoryMapper cats;
    private TagMapper tags;
    private AnnotationMapper annos;
    private AlbumMapper albums;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        galleries = data.mapper(GalleryMapper.class);
        photos = data.mapper(PhotoMapper.class);
        cats = data.mapper(CategoryMapper.class);
        tags = data.mapper(TagMapper.class);
        annos = data.mapper(AnnotationMapper.class);
        albums = data.mapper(AlbumMapper.class);
    }

    private Gallery newGallery(String owner, String name) {
        Gallery g = new Gallery();
        g.setId(UUID.randomUUID().toString());
        g.setOwnerId(owner);
        g.setName(name);
        g.setPrefix("photos/" + name + "/");
        g.setCreatedAt(LocalDateTime.now());
        galleries.insert(g);
        galleries.insertMember(g.getId(), owner, "owner");
        return g;
    }

    @Test
    @DisplayName("删库级联全清验证")
    void deleteGalleryCascades() {
        Gallery g = newGallery("carol", "级联库");
        String gid = g.getId();
        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setUserId("carol");
        p.setGalleryId(gid);
        p.setObjectKey("photos/" + gid + "/a.jpg");
        p.setFormat("jpg");
        p.setCreatedAt(LocalDateTime.now());
        photos.insert(p);

        Category cat = new Category();
        cat.setId(UUID.randomUUID().toString());
        cat.setGalleryId(gid);
        cat.setUserId("carol");
        cat.setName("子目录");
        cat.setCreatedAt(LocalDateTime.now());
        cats.insert(cat);
        cats.insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), p.getId());

        Tag tag = new Tag();
        tag.setId(UUID.randomUUID().toString());
        tag.setGalleryId(gid);
        tag.setName("风景");
        tag.setCreatedAt(LocalDateTime.now());
        tags.insert(tag);
        tags.link(p.getId(), tag.getId());

        Annotation anno = new Annotation();
        anno.setId(UUID.randomUUID().toString());
        anno.setPhotoId(p.getId());
        anno.setUserId("carol");
        anno.setBody("待删除");
        anno.setCreatedAt(LocalDateTime.now());
        annos.insert(anno);

        Album al = new Album();
        al.setId(UUID.randomUUID().toString());
        al.setUserId("carol");
        al.setName("相册");
        al.setCreatedAt(LocalDateTime.now());
        albums.insert(al);
        albums.insertPhoto(UUID.randomUUID().toString(), al.getId(), p.getId());

        assertEquals(1, photos.timeline(gid, null, 10, 0).size());
        assertEquals(1, annos.listByPhoto(p.getId()).size());
        assertEquals(1, cats.listByGallery(gid).size());
        assertEquals(1, tags.listByGallery(gid).size());
        assertEquals(1, albums.listPhotos(al.getId()).size());

        // 与 VisionEndpoints.deleteGallery 处理器序列完全一致
        galleries.deleteAnnotationsByGallery(gid);
        galleries.deletePhotoLinksByGallery(gid);
        galleries.deleteAlbumPhotosByGallery(gid);
        galleries.deletePhotoTagLinksByGallery(gid);
        galleries.deleteTagsByGallery(gid);
        galleries.deletePhotosByGallery(gid);
        galleries.deleteCategoriesByGallery(gid);
        galleries.deleteMembers(gid);
        galleries.delete(gid);

        assertNull(galleries.findById(gid));
        assertTrue(galleries.listMembers(gid).isEmpty());
        assertEquals(0, photos.timeline(gid, null, 10, 0).size());
        assertTrue(annos.listByPhoto(p.getId()).isEmpty());
        assertTrue(cats.listByGallery(gid).isEmpty());
        assertTrue(tags.listByGallery(gid).isEmpty());
        assertTrue(albums.listPhotos(al.getId()).isEmpty());
    }
}
