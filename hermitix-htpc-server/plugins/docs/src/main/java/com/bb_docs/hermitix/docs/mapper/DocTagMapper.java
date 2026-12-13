package com.bb_docs.hermitix.docs.mapper;

import org.apache.ibatis.annotations.Param;

import com.bb_docs.hermitix.docs.model.DocTag;

import java.util.List;

/** V3 标签实体 Mapper（第 184 轮）；SQL 见同包 DocTagMapper.xml。 */
public interface DocTagMapper {

    List<DocTag> findAll();

    DocTag findById(String id);

    /** 第240轮：设/改空间密码（Argon2id 散列由服务层算好）。 */
    int setPassword(@Param("id") String id, @Param("passwordHash") String passwordHash);

    /** 第240轮：取消空间密码。 */
    int clearPassword(@Param("id") String id);

    int insert(DocTag tag);

    int update(DocTag tag);

    int countChildren(String parentId);

    int deleteById(String id);
}
