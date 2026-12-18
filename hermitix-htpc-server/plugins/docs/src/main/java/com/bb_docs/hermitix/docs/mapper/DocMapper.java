package com.bb_docs.hermitix.docs.mapper;

import com.bb_docs.hermitix.docs.model.DocItem;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 文档；SQL 见同包 DocMapper.xml（含标签聚合列）。 */
public interface DocMapper {

    DocItem findById(@Param("id") String id);

    /** SEC docs 收口批（缺口2）：端点读口按请求者作用域（非属主=不可见=不存在；对齐 book findByIdVisible 先例） */
    DocItem findByIdVisible(@Param("id") String id, @Param("userId") String userId);

    /** 库列表 + 检索（q 匹配标题/内容文本；tag 过滤）——LIKE 路径（H2/兜底） */
    List<DocItem> search(@Param("q") String q, @Param("tag") String tag,
                         @Param("limit") int limit, @Param("offset") int offset);

    /** SEC docs 收口批（缺口1）：端点检索按请求者作用域（全局 search 保留供内部/测试语义） */
    List<DocItem> searchVisible(@Param("userId") String userId, @Param("q") String q, @Param("tag") String tag,
                                @Param("limit") int limit, @Param("offset") int offset);

    /** ngram 全文检索（MySQL FULLTEXT MATCH...AGAINST；EN-1）。第298轮·D1：回落段——仅 LIKE 段（search）零命中时执行。 */
    List<DocItem> searchFulltext(@Param("q") String q, @Param("qLike") String qLike, @Param("tag") String tag,
                                 @Param("limit") int limit, @Param("offset") int offset);

    /** SEC docs 收口批（缺口1）：ngram 全文检索按请求者作用域（MySQL 路径）。第298轮·D1：回落段（仅 LIKE 段零命中时执行）。 */
    List<DocItem> searchFulltextVisible(@Param("userId") String userId, @Param("q") String q, @Param("qLike") String qLike,
                                        @Param("tag") String tag, @Param("limit") int limit, @Param("offset") int offset);

    long count();

    int insert(DocItem doc);

    int insertTag(@Param("id") String id, @Param("docId") String docId, @Param("tag") String tag);

    int deleteTags(@Param("docId") String docId);

    /** 第252轮：删除文档（审核暴露的缺口）。 */
    int delete(@Param("id") String id);
}
