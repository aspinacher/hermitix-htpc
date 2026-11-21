package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Photo;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 照片；SQL 见同包 PhotoMapper.xml（扫描判重/批量写/时间线分组）。 */
public interface PhotoMapper {

    Photo findById(@Param("id") String id);

    /** 扫描批量判重：按 object_key 集合取回已存在行 */
    List<Photo> findByKeys(@Param("keys") List<String> keys);

    /** 时间线：可选日期过滤（YYYY-MM-DD），按 taken_at 倒序分页 */
    List<Photo> timeline(@Param("date") String date, @Param("limit") int limit, @Param("offset") int offset);

    /** 时间线组合筛选（VI-9）：分类/未分类/时间范围/格式/文件名关键词，条件可任意组合 */
    List<Photo> timelineFiltered(@Param("date") String date, @Param("categoryId") String categoryId,
            @Param("uncategorized") Boolean uncategorized, @Param("from") String from, @Param("to") String to,
            @Param("format") String format, @Param("q") String q,
            @Param("limit") int limit, @Param("offset") int offset);

    /** 筛选条件下的日期清单（时间线分组头与网格一致） */
    List<String> datesFiltered(@Param("categoryId") String categoryId, @Param("uncategorized") Boolean uncategorized,
            @Param("from") String from, @Param("to") String to, @Param("format") String format, @Param("q") String q);

    /** 有照片的日期清单（时间线分组头） */
    List<String> dates();

    long count();

    int insert(Photo photo);

    /** 扫描批量写：单语句多值 INSERT */
    int insertBatch(@Param("list") List<Photo> photos);

    /** 扫描刷新：仅补齐空字段（宽高/拍摄时间），不覆盖既有值 */
    int refresh(Photo photo);

    /** 回写缩略图对象 key（VI-10） */
    int setThumbKey(@Param("id") String id, @Param("thumbKey") String thumbKey);
}
