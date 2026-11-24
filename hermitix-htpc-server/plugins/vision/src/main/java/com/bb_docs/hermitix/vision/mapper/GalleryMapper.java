package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.GalleryMember;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 图库+成员（v2 权限容器）；SQL 见同包 GalleryMapper.xml。 */
public interface GalleryMapper {

    int insert(Gallery gallery);

    Gallery findById(@Param("id") String id);

    /** 我的图库（owner 或成员），带当前用户角色（my_role） */
    List<Gallery> listByUser(@Param("userId") String userId);

    /** 当前用户在某图库的角色；null=非成员 */
    String roleOf(@Param("galleryId") String galleryId, @Param("userId") String userId);

    /** 用户默认图库（最早成为成员的库；迁移回填的「默认图库」最先） */
    Gallery findDefault(@Param("userId") String userId);

    int update(@Param("id") String id, @Param("name") String name, @Param("prefix") String prefix);

    int delete(@Param("id") String id);

    int insertMember(@Param("galleryId") String galleryId, @Param("userId") String userId, @Param("role") String role);

    /** 自审：成员角色更新（重复添加幂等——裸 INSERT 曾撞 PK 返回 500） */
    int updateMemberRole(@Param("galleryId") String galleryId, @Param("userId") String userId, @Param("role") String role);

    int deleteMember(@Param("galleryId") String galleryId, @Param("userId") String userId);

    List<GalleryMember> listMembers(@Param("galleryId") String galleryId);

    long countByName(@Param("ownerId") String ownerId, @Param("name") String name);

    /** 删库级联（DB 层；物理文件按 deleteFiles 参数另行处理）：批注→链接→标签→照片→分类 */
    int deleteAnnotationsByGallery(@Param("galleryId") String galleryId);

    int deletePhotoLinksByGallery(@Param("galleryId") String galleryId);

    int deleteAlbumPhotosByGallery(@Param("galleryId") String galleryId);

    int deletePhotoTagLinksByGallery(@Param("galleryId") String galleryId);

    int deleteTagsByGallery(@Param("galleryId") String galleryId);

    int deletePhotosByGallery(@Param("galleryId") String galleryId);

    int deleteCategoriesByGallery(@Param("galleryId") String galleryId);

    int deleteMembers(@Param("galleryId") String galleryId);
}
