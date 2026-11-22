package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaItem;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 媒体条目；SQL 见同包 MediaItemMapper.xml（U-3：mapper XML 为主，含 insertBatch 单语句多值批量写）。 */
public interface MediaItemMapper {

    MediaItem findById(@Param("id") String id);

    MediaItem findByObjectKey(@Param("objectKey") String objectKey);

    /** 库扫描批量判重：按 object_key 集合取回已存在行（分块 IN 查询用） */
    List<MediaItem> findByKeys(@Param("keys") List<String> keys);

    List<MediaItem> listByLibrary(@Param("libraryId") String libraryId,
                                  @Param("limit") int limit,
                                  @Param("offset") int offset);

    List<MediaItem> listByCategory(@Param("categoryId") String categoryId,
                                   @Param("limit") int limit,
                                   @Param("offset") int offset);

    /** 层级语义：按分类子树 id 集合取条目（选中父分类 = 子孙全含） */
    List<MediaItem> listByCategories(@Param("ids") List<String> ids,
                                     @Param("limit") int limit,
                                     @Param("offset") int offset);

    List<MediaItem> listRecent(@Param("limit") int limit, @Param("offset") int offset);

    long count();

    long countByCategory(@Param("categoryId") String categoryId);

    /** 层级语义：按分类子树 id 集合计数 */
    long countByCategories(@Param("ids") List<String> ids);

    long countByLibrary(@Param("libraryId") String libraryId);

    long countUncategorized();

    int insert(MediaItem item);

    /** 扫描批量写：单语句多值 INSERT（XML 实现，见 MediaItemMapper.xml insertBatch） */
    int insertBatch(@Param("list") List<MediaItem> items);

    /** 登记扫描结果：对象已存在时补齐缺失的元信息，不重复插入 */
    int refresh(MediaItem item);

    /** 更新标题 / 分类归属（局部更新，null 表示不改） */
    int updateMeta(@Param("id") String id,
                   @Param("titleRaw") String titleRaw,
                   @Param("categoryId") String categoryId);

    /** 分类被删除时解除媒体归属 */
    int clearCategory(@Param("categoryId") String categoryId);

    int deleteById(@Param("id") String id);
}
