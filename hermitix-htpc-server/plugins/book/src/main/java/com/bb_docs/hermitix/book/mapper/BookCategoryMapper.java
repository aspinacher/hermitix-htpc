package com.bb_docs.hermitix.book.mapper;

import com.bb_docs.hermitix.book.model.BookCategory;
import com.bb_docs.hermitix.book.model.BookCategoryLink;

import java.util.List;

/** V2 书籍分类 Mapper（第 187 轮）；SQL 见同包 BookCategoryMapper.xml。 */
public interface BookCategoryMapper {

    List<BookCategory> findAll();

    BookCategory findById(String id);

    int insert(BookCategory cat);

    int update(BookCategory cat);

    int countChildren(String parentId);

    int deleteById(String id);

    List<BookCategoryLink> linksByBook(String bookId);

    List<String> bookIdsByCategory(String categoryId);

    int insertLink(BookCategoryLink link);

    int deleteLink(@org.apache.ibatis.annotations.Param("bookId") String bookId, @org.apache.ibatis.annotations.Param("categoryId") String categoryId);
}
