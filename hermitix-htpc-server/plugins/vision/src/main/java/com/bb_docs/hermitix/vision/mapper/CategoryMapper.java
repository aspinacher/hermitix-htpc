package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Category;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 分类（VI-5）；SQL 见同包 CategoryMapper.xml。 */
public interface CategoryMapper {

    /** 分类列表（含 photo_count 聚合计数列 → photoCount） */
    List<Category> listByUser(@Param("userId") String userId);

    /** v2：图库私有分类列表（photo_count=目录前缀计数，物理联动口径） */
    List<Category> listByGallery(@Param("galleryId") String galleryId);

    /** v2：图库内按名找分类（扫描自动建分类用） */
    Category findByName(@Param("galleryId") String galleryId, @Param("name") String name);

    Category findById(@Param("id") String id);

    int insert(Category category);

    /** 动态更新：仅覆盖非空字段；parentId 由端点层管控（空串=移到根） */
    int update(@Param("id") String id, @Param("name") String name, @Param("color") String color, @Param("sort") Integer sort, @Param("parentId") String parentId);

    /** 第249轮：相册内分类平面列表（album_id 匹配） */
    List<Category> listByAlbum(@Param("albumId") String albumId);

    /** 多级树：直接子节点（parent_id 匹配） */
    List<Category> listChildren(@Param("parentId") String parentId);

    /** 防环：沿 parent 链上溯取祖先链（纯内存判环，禁递归 SQL） */
    List<Category> listAncestorChain(@Param("id") String id);

    int delete(@Param("id") String id);

    /** 删除分类时先解绑全部照片归属 */
    int deletePhotoLinks(@Param("categoryId") String categoryId);

    /** 取消单张照片标记 */
    int deletePhotoLink(@Param("categoryId") String categoryId, @Param("photoId") String photoId);

    /** 批量标记判重：返回该分类下已存在的 photo_id */
    List<String> existingPhotoIds(@Param("categoryId") String categoryId, @Param("photoIds") List<String> photoIds);

    /** 单条标记（幂等由调用方先查 existingPhotoIds 保证；唯一索引兜底） */
    int insertPhotoLink(@Param("id") String id, @Param("categoryId") String categoryId, @Param("photoId") String photoId);

    /** 照片详情聚合：照片所属分类 */
    List<Category> listByPhoto(@Param("photoId") String photoId);
}
