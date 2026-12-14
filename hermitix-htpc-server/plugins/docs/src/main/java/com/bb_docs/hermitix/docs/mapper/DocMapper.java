package com.bb_docs.hermitix.docs.mapper;

import com.bb_docs.hermitix.docs.model.DocItem;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 文档；SQL 见同包 DocMapper.xml（含标签聚合列）。 */
public interface DocMapper {

    DocItem findById(@Param("id") String id);

    /** 库列表 + 检索（q 匹配标题/内容文本；tag 过滤）——LIKE 路径（H2/兜底） */
    List<DocItem> search(@Param("q") String q, @Param("tag") String tag,
                         @Param("limit") int limit, @Param("offset") int offset);

    /** ngram 全文检索（MySQL FULLTEXT MATCH...AGAINST；EN-1） */
    List<DocItem> searchFulltext(@Param("q") String q, @Param("qLike") String qLike, @Param("tag") String tag,
                                 @Param("limit") int limit, @Param("offset") int offset);

    long count();

    int insert(DocItem doc);

    int insertTag(@Param("id") String id, @Param("docId") String docId, @Param("tag") String tag);

    int deleteTags(@Param("docId") String docId);

    /** 第252轮：删除文档（审核暴露的缺口）。 */
    int delete(@Param("id") String id);
}
