package com.bb_docs.hermitix.book.mapper;

import org.apache.ibatis.annotations.Param;

import com.bb_docs.hermitix.book.model.BookCategory;
import com.bb_docs.hermitix.book.model.BookCategoryLink;

import java.util.List;

/** V2 书籍分类 Mapper（第 187 轮）；SQL 见同包 BookCategoryMapper.xml。 */
public interface BookCategoryMapper {

    List<BookCategory> findAll();

    BookCategory findById(String id);

    /** 第240轮：设/改空间密码（Argon2id 散列由服务层算好）。 */
    int setPassword(@Param("id") String id, @Param("passwordHash") String passwordHash);

    /** 第240轮：取消空间密码。 */
    int clearPassword(@Param("id") String id);

    int insert(BookCategory cat);

    int update(BookCategory cat);

    int countChildren(String parentId);

    int deleteById(String id);

    List<BookCategoryLink> linksByBook(String bookId);

    List<String> bookIdsByCategory(String categoryId);

    int insertLink(BookCategoryLink link);

    int deleteLink(@org.apache.ibatis.annotations.Param("bookId") String bookId, @org.apache.ibatis.annotations.Param("categoryId") String categoryId);
}
