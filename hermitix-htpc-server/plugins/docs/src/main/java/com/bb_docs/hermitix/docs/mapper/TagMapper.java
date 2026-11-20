package com.bb_docs.hermitix.docs.mapper;

import java.util.List;

/** 标签查询；SQL 见同包 TagMapper.xml。 */
public interface TagMapper {

    /** 全部已用标签（去重） */
    List<String> allTags();
}
