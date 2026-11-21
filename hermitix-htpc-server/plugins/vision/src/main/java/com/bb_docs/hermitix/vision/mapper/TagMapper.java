package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Tag;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 标签（v2，一图多标签：photo↔tag 多对多）；SQL 见同包 TagMapper.xml。 */
public interface TagMapper {

    /** 图库标签列表（含 photo_count 聚合计数列 → photoCount） */
    List<Tag> listByGallery(@Param("galleryId") String galleryId);

    Tag findById(@Param("id") String id);

    Tag findByName(@Param("galleryId") String galleryId, @Param("name") String name);

    int insert(Tag tag);

    /** 删标签：先解绑全部照片归属（调用方保证顺序） */
    int delete(@Param("id") String id);

    int deletePhotoLinks(@Param("tagId") String tagId);

    /** 照片的全部标签 */
    List<Tag> listByPhoto(@Param("photoId") String photoId);

    /** 打标签（多对多；幂等由唯一索引+调用方查重兜底） */
    int link(@Param("photoId") String photoId, @Param("tagId") String tagId);

    /** 移除标签 */
    int unlink(@Param("photoId") String photoId, @Param("tagId") String tagId);
}
