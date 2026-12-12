package com.bb_docs.hermitix.docs.mapper;

import com.bb_docs.hermitix.docs.model.DocTag;

import java.util.List;

/** V3 标签实体 Mapper（第 184 轮）；SQL 见同包 DocTagMapper.xml。 */
public interface DocTagMapper {

    List<DocTag> findAll();

    DocTag findById(String id);

    int insert(DocTag tag);

    int update(DocTag tag);

    int countChildren(String parentId);

    int deleteById(String id);
}
