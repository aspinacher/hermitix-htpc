package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.MediaItem;
import org.apache.ibatis.annotations.Delete;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;
import org.apache.ibatis.annotations.Update;

import java.util.List;

public interface MediaItemMapper {

    @Select("SELECT * FROM media_item WHERE id = #{id}")
    MediaItem findById(@Param("id") String id);

    @Select("SELECT * FROM media_item WHERE object_key = #{objectKey} LIMIT 1")
    MediaItem findByObjectKey(@Param("objectKey") String objectKey);

    /** 库扫描批量判重：按 object_key 集合取回已存在行（分块 IN 查询用） */
    @Select("<script>SELECT id, object_key, file_size, title_raw FROM media_item WHERE object_key IN "
            + "<foreach collection='keys' item='k' open='(' separator=',' close=')'>#{k}</foreach></script>")
    List<MediaItem> findByKeys(@Param("keys") List<String> keys);

    @Select("SELECT * FROM media_item WHERE library_id = #{libraryId} ORDER BY created_at DESC LIMIT #{limit} OFFSET #{offset}")
    List<MediaItem> listByLibrary(@Param("libraryId") String libraryId,
                                  @Param("limit") int limit,
                                  @Param("offset") int offset);

    @Select("SELECT * FROM media_item WHERE category_id = #{categoryId} ORDER BY created_at DESC LIMIT #{limit} OFFSET #{offset}")
    List<MediaItem> listByCategory(@Param("categoryId") String categoryId,
                                   @Param("limit") int limit,
                                   @Param("offset") int offset);

    @Select("SELECT * FROM media_item ORDER BY created_at DESC LIMIT #{limit} OFFSET #{offset}")
    List<MediaItem> listRecent(@Param("limit") int limit, @Param("offset") int offset);

    @Select("SELECT COUNT(*) FROM media_item")
    long count();

    @Select("SELECT COUNT(*) FROM media_item WHERE category_id = #{categoryId}")
    long countByCategory(@Param("categoryId") String categoryId);

    @Select("SELECT COUNT(*) FROM media_item WHERE library_id = #{libraryId}")
    long countByLibrary(@Param("libraryId") String libraryId);

    @Select("SELECT COUNT(*) FROM media_item WHERE category_id IS NULL")
    long countUncategorized();

    @Insert("INSERT INTO media_item (id, library_id, category_id, object_key, file_path, file_size, duration, "
            + "codec_video, codec_audio, width, height, bitrate, hash_md5, title_raw, created_at) "
            + "VALUES (#{id}, #{libraryId}, #{categoryId}, #{objectKey}, #{filePath}, #{fileSize}, #{duration}, "
            + "#{codecVideo}, #{codecAudio}, #{width}, #{height}, #{bitrate}, #{hashMd5}, #{titleRaw}, #{createdAt})")
    int insert(MediaItem item);

    /** 登记扫描结果：对象已存在时补齐缺失的元信息，不重复插入 */
    @Update("UPDATE media_item SET category_id = COALESCE(#{categoryId}, category_id), "
            + "file_size = COALESCE(#{fileSize}, file_size), title_raw = COALESCE(#{titleRaw}, title_raw) "
            + "WHERE object_key = #{objectKey}")
    int refresh(MediaItem item);

    /** 更新标题 / 分类归属（局部更新，null 表示不改） */
    @Update("UPDATE media_item SET title_raw = COALESCE(#{titleRaw}, title_raw), "
            + "category_id = #{categoryId} WHERE id = #{id}")
    int updateMeta(@Param("id") String id,
                   @Param("titleRaw") String titleRaw,
                   @Param("categoryId") String categoryId);

    /** 分类被删除时解除媒体归属 */
    @Update("UPDATE media_item SET category_id = NULL WHERE category_id = #{categoryId}")
    int clearCategory(@Param("categoryId") String categoryId);

    @Delete("DELETE FROM media_item WHERE id = #{id}")
    int deleteById(@Param("id") String id);
}
