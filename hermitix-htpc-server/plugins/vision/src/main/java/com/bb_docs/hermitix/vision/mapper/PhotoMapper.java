package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Photo;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 照片；SQL 见同包 PhotoMapper.xml（扫描判重/批量写/时间线分组）。 */
public interface PhotoMapper {

    Photo findById(@Param("id") String id);

    /** 扫描批量判重：按 object_key 集合取回已存在行 */
    List<Photo> findByKeys(@Param("keys") List<String> keys);

    /** 时间线：图库作用域 + 可选日期过滤（YYYY-MM-DD），按 taken_at 倒序分页 */
    List<Photo> timeline(@Param("galleryId") String galleryId, @Param("date") String date, @Param("limit") int limit, @Param("offset") int offset);

    /** 时间线组合筛选（VI-9）：分类/未分类/时间范围/格式/文件名关键词，条件可任意组合 */
    List<Photo> timelineFiltered(@Param("galleryId") String galleryId, @Param("date") String date, @Param("categoryId") String categoryId,
            @Param("uncategorized") Boolean uncategorized, @Param("from") String from, @Param("to") String to,
            @Param("format") String format, @Param("q") String q, @Param("tagId") String tagId, @Param("albumId") String albumId,
            @Param("limit") int limit, @Param("offset") int offset);

    /** 筛选条件下的日期清单（时间线分组头与网格一致） */
    List<String> datesFiltered(@Param("galleryId") String galleryId, @Param("categoryId") String categoryId, @Param("uncategorized") Boolean uncategorized,
            @Param("from") String from, @Param("to") String to, @Param("format") String format, @Param("q") String q, @Param("tagId") String tagId, @Param("albumId") String albumId);

    /** 有照片的日期清单（时间线分组头，图库作用域） */
    List<String> dates(@Param("galleryId") String galleryId);

    long count();

    int insert(Photo photo);

    /** 扫描批量写：单语句多值 INSERT */
    int insertBatch(@Param("list") List<Photo> photos);

    /** 扫描刷新：仅补齐空字段（宽高/拍摄时间），不覆盖既有值 */
    int refresh(Photo photo);

    /** 回写缩略图对象 key（VI-10） */
    int setThumbKey(@Param("id") String id, @Param("thumbKey") String thumbKey);

    /** v2：图库内全部照片（移动检测/级联用） */
    List<Photo> findByGallery(@Param("galleryId") String galleryId);

    /** v2：图库内某目录前缀下的照片（分类物理联动） */
    List<Photo> findByPrefix(@Param("galleryId") String galleryId, @Param("prefix") String prefix);

    /** v2：图库内某目录前缀下的照片数（删分类非空校验/计数） */
    long countByPrefix(@Param("galleryId") String galleryId, @Param("prefix") String prefix);

    /** v2：删除单行（扫描真删除/删库级联配合关联清理） */

    /** VC-20：同图库内容哈希查询（幂等上传去重；取最新一条）。 */
    java.util.Optional<Photo> findByGalleryAndHash(@Param("galleryId") String galleryId, @Param("hash") String hash);

    int deleteRow(@Param("id") String id);

    int deleteAnnotationsByPhoto(@Param("photoId") String photoId);

    int deletePhotoLinksByPhoto(@Param("photoId") String photoId);

    int deletePhotoTagLinksByPhoto(@Param("photoId") String photoId);

    /** v2 物理联动：移动照片（对象迁移后回写 key 与缩略图 key） */
    int updateKey(@Param("id") String id, @Param("objectKey") String objectKey, @Param("thumbKey") String thumbKey);

    /** v2：回填内容哈希（老照片扫描补算） */
    int setHash(@Param("id") String id, @Param("hash") String hash);
}
