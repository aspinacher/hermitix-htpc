package com.bb_docs.hermitix.book.mapper;

import com.bb_docs.hermitix.book.model.Book;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 书籍；SQL 见同包 BookMapper.xml。 */
public interface BookMapper {

    Book findById(@Param("id") String id);

    /** SEC-04：端点读口按请求者作用域（非属主=不可见=不存在） */
    Book findByIdVisible(@Param("id") String id, @Param("userId") String userId);

    Book findByKey(@Param("objectKey") String objectKey);

    /** 书架 + 检索（q 匹配标题/作者；空 q 全量） */
    List<Book> search(@Param("q") String q, @Param("limit") int limit, @Param("offset") int offset);

    /** SEC-04/06：端点书架与上传 dedup 按请求者作用域（count/内部统计仍用全局 search） */
    List<Book> searchVisible(@Param("userId") String userId, @Param("q") String q,
            @Param("categoryIds") java.util.List<String> categoryIds, @Param("nodeId") String nodeId,
            @Param("limit") int limit, @Param("offset") int offset);

    long count();

    /** 第252轮：删除书籍（审核暴露的缺口；属主校验在端点层用 findByIdVisible）。 */
    int delete(@Param("id") String id);

    int insert(Book book);
}
