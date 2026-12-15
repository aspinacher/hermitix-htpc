package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaItem;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 媒体条目；SQL 见同包 MediaItemMapper.xml（U-3：mapper XML 为主，含 insertBatch 单语句多值批量写）。 */
public interface MediaItemMapper {

    MediaItem findById(@Param("id") String id);

    MediaItem findByObjectKey(@Param("objectKey") String objectKey);

    /**
     * Q-P17b：同影片（tmdb_id 相同）的**全部版本条目**（跨 media_metadata join；
     * 原型 media.detail「版本」Tab = 同一影片的多个文件版本，如 4K 原盘 / 1080p / 720p）。
     * 无 tmdb_id 的条目**不入版本列表**（无分组依据 → 诚实留空）。
     */
    List<MediaItem> listByTmdbId(@Param("tmdbId") long tmdbId);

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

    /** COM-04 全局搜索 video 域：q 文本检索（title_raw/object_key LIKE ESCAPE '#'；调用方已转义通配符，q 非空）。 */
    List<MediaItem> search(@Param("q") String q, @Param("limit") int limit, @Param("offset") int offset);

    /** COM-04 全局搜索 video 域：q 命中计数（与 search 同口径）。 */
    long countSearch(@Param("q") String q);

    List<MediaItem> listByTaxNode(@Param("nodeId") String nodeId, @Param("limit") int limit, @Param("offset") int offset);

    long countByTaxNode(@Param("nodeId") String nodeId);

    long count();

    long countByCategory(@Param("categoryId") String categoryId);

    /** 层级语义：按分类子树 id 集合计数 */
    long countByCategories(@Param("ids") List<String> ids);

    long countByLibrary(@Param("libraryId") String libraryId);

    long countUncategorized();

    int insert(MediaItem item);

/** ㊿+25轮：条目库归属分配（网页版上传后入库；libraryId 允许 null = 移出库）。 */
int updateLibrary(@Param("id") String id, @Param("libraryId") String libraryId);

    /** 扫描批量写：单语句多值 INSERT（XML 实现，见 MediaItemMapper.xml insertBatch） */
    int insertBatch(@Param("list") List<MediaItem> items);

    /** 登记扫描结果：对象已存在时补齐缺失的元信息，不重复插入 */
    int refresh(MediaItem item);

    /** 更新标题 / 分类归属（局部更新，null 表示不改） */
    int updateMeta(@Param("id") String id,
                   @Param("titleRaw") String titleRaw,
                   @Param("categoryId") String categoryId);

    /** Q-P17b-meta: 探测元数据落库（局部更新；null 表示不改，不覆盖已有值）。 */
    int updateProbeMeta(@Param("id") String id,
                       @Param("duration") Integer duration,
                       @Param("width") Integer width,
                       @Param("height") Integer height,
                       @Param("codecVideo") String codecVideo,
                       @Param("codecAudio") String codecAudio,
                       @Param("bitrate") Integer bitrate);

    /** 分类被删除时解除媒体归属 */
    int clearCategory(@Param("categoryId") String categoryId);

    int deleteById(@Param("id") String id);
}
