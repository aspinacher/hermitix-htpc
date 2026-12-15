package com.bb_docs.hermitix.docs.mapper;

import com.bb_docs.hermitix.docs.model.BlockDoc;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 块式文档（docs/10 V-D1）；SQL 见同包 BlockDocMapper.xml。update 按乐观锁 version 匹配，返回受影响行数（0=冲突）。 */
public interface BlockDocMapper {

    int insert(BlockDoc doc);

    BlockDoc findById(@Param("id") String id);

    /** SEC docs 收口批（缺口3）：端点读口按请求者作用域（非属主=不可见=不存在）；回收站/还原路径仍用 findById */
    BlockDoc findByIdVisible(@Param("id") String id, @Param("userId") String userId);

    /** 当前用户全部块式文档，updated_at 倒序（最近编辑在前） */
    List<BlockDoc> listByUser(@Param("userId") String userId);

    /** 自审：按标题过滤（q 为空时等同全量；UI 搜索框，轮 232）。 */
    List<BlockDoc> searchByUser(@Param("userId") String userId, @Param("q") String q);

    /** 乐观锁更新：WHERE id=? AND version=?，SET version=version+1；0 行=版本冲突（端点层转 409） */
    int update(BlockDoc doc);

    int delete(@Param("id") String id);
}
