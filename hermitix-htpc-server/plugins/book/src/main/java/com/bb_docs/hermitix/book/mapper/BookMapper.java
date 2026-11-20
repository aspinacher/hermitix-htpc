package com.bb_docs.hermitix.book.mapper;

import com.bb_docs.hermitix.book.model.Book;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 书籍；SQL 见同包 BookMapper.xml。 */
public interface BookMapper {

    Book findById(@Param("id") String id);

    Book findByKey(@Param("objectKey") String objectKey);

    /** 书架 + 检索（q 匹配标题/作者；空 q 全量） */
    List<Book> search(@Param("q") String q, @Param("limit") int limit, @Param("offset") int offset);

    long count();

    int insert(Book book);
}
