package com.bb_docs.hermitix.book.mapper;

import com.bb_docs.hermitix.book.model.BookNote;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** BOO-04 笔记；SQL 见同包 BookNoteMapper.xml（同位置允许多条，无唯一约束）。 */
public interface BookNoteMapper {

    /** 某书某用户的笔记列表（created_at 升序，id 次序破同刻平票）。 */
    List<BookNote> listByBook(@Param("userId") String userId, @Param("bookId") String bookId);

    /** 按主键+用户+书三元定位（行级作用域；越权行查不到=404 语义）。 */
    BookNote find(@Param("id") String id, @Param("userId") String userId, @Param("bookId") String bookId);

    int insert(BookNote note);

    /** 更新 position/text 并刷新 updated_at（服务层先读改写，语义同 ProgressMapper.update）。 */
    int update(@Param("id") String id, @Param("userId") String userId, @Param("bookId") String bookId,
               @Param("position") String position, @Param("text") String text);

    int delete(@Param("id") String id, @Param("userId") String userId, @Param("bookId") String bookId);

    /** 书删除级联清理（BOO-04 删除联动，对齐删书解绑分类链接的既有惯例）。 */
    int deleteByBook(@Param("bookId") String bookId);
}
