package com.bb_docs.hermitix.data;

import org.apache.ibatis.annotations.Param;

/** 测试 mapper：XML 在 src/test/resources/mapper/NoteMapper.xml（FP-C34 验证）。 */
public interface NoteMapper {

    int insert(Note note);

    int updateTitle(@Param("id") long id, @Param("title") String title);

    Note selectById(long id);

    int countAll();
}
