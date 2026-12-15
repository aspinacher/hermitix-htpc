package com.bb_docs.hermitix.book.mapper;

import com.bb_docs.hermitix.book.model.Book;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/**
 * BOO-24 阅读状态/想读清单/统计 + BOO-02 元数据落库（新逻辑独立 mapper，BookMapper 零改动）。
 * SQL 见同包 BookStatusMapper.xml；全部按 user_id 属主作用域（SEC-04 口径）。
 */
public interface BookStatusMapper {

    /** 阅读状态闭集 want|reading|finished；status=null → 置 NULL（取消想读）。 */
    int updateStatus(@Param("id") String id, @Param("userId") String userId,
            @Param("status") String status);

    /** 某状态书籍清单（想读清单数据面；created_at 降序）。 */
    List<Book> listByStatus(@Param("userId") String userId, @Param("status") String status,
            @Param("limit") int limit, @Param("offset") int offset);

    /** 某状态书籍计数；status=null → read_status IS NULL（未标记）。 */
    long countByStatus(@Param("userId") String userId, @Param("status") String status);

    long countTotal(@Param("userId") String userId);

    /** file_size 合计（COALESCE 0，永不回 null）。 */
    long sumFileSize(@Param("userId") String userId);

    /** 有进度记录的书籍数（book_progress 同 user×book 作用域）。 */
    long countWithProgress(@Param("userId") String userId);

    long countBookmarks(@Param("userId") String userId);

    long countNotes(@Param("userId") String userId);

    long countByFormat(@Param("userId") String userId, @Param("format") String format);

    /** BOO-02：元数据四列整组更新（调用方读改写：未提供字段=原值，显式清除=null）。 */
    int updateMetadata(@Param("id") String id, @Param("userId") String userId,
            @Param("isbn") String isbn, @Param("publisher") String publisher,
            @Param("publishedYear") Integer publishedYear, @Param("summary") String summary);
}
