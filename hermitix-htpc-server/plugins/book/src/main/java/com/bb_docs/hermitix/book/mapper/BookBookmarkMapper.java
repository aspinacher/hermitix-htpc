package com.bb_docs.hermitix.book.mapper;

import com.bb_docs.hermitix.book.model.BookBookmark;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** BOO-04 书签；SQL 见同包 BookBookmarkMapper.xml（user+book+position 唯一→幂等）。 */
public interface BookBookmarkMapper {

    /** 某书某用户的书签列表（created_at 升序，id 次序破同刻平票）。 */
    List<BookBookmark> listByBook(@Param("userId") String userId, @Param("bookId") String bookId);

    /** 幂等查重：同 user×book×position 至多一行（唯一索引兜底）。 */
    BookBookmark findByPosition(@Param("userId") String userId, @Param("bookId") String bookId,
                                @Param("position") String position);

    /** 按主键+用户+书三元定位（行级作用域；越权行查不到=404 语义）。 */
    BookBookmark find(@Param("id") String id, @Param("userId") String userId, @Param("bookId") String bookId);

    int insert(BookBookmark bookmark);

    int delete(@Param("id") String id, @Param("userId") String userId, @Param("bookId") String bookId);

    /** 书删除级联清理（BOO-04 删除联动，对齐删书解绑分类链接的既有惯例）。 */
    int deleteByBook(@Param("bookId") String bookId);
}
