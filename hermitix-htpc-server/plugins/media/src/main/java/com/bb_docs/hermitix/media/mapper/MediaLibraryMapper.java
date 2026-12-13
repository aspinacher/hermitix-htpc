package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaLibrary;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 媒体库；SQL 见同包 MediaLibraryMapper.xml（U-3：mapper XML 为主）。 */
public interface MediaLibraryMapper {

    List<MediaLibrary> findAll();

    MediaLibrary findById(@Param("id") String id);

    int countById(@Param("id") String id);

    /** 第239轮：设/改空间密码（Argon2id 散列由服务层算好）。 */
    int setPassword(@Param("id") String id, @Param("passwordHash") String passwordHash);

    /** 第239轮：取消空间密码。 */
    int clearPassword(@Param("id") String id);

    int insert(MediaLibrary lib);
}
