package com.bb_docs.hermitix.book.mapper;

import com.bb_docs.hermitix.book.model.ReadingProgress;
import org.apache.ibatis.annotations.Param;

/** 阅读进度；SQL 见同包 ProgressMapper.xml（user+book 唯一）。 */
public interface ProgressMapper {

    ReadingProgress find(@Param("userId") String userId, @Param("bookId") String bookId);

    int insert(ReadingProgress progress);

    /** 保存/覆盖进度（存在则更新，语义由服务层 upsert 组织） */
    int update(@Param("userId") String userId, @Param("bookId") String bookId,
               @Param("position") String position, @Param("percent") Integer percent);
}
