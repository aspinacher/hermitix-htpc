package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.MediaLibrary;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;

import java.util.List;

public interface MediaLibraryMapper {

    @Select("SELECT * FROM media_library ORDER BY created_at DESC")
    List<MediaLibrary> findAll();

    @Select("SELECT * FROM media_library WHERE id = #{id}")
    MediaLibrary findById(@Param("id") String id);

    @Insert("INSERT INTO media_library (id, name, type, storage_path, scan_cron, created_at) "
            + "VALUES (#{id}, #{name}, #{type}, #{storagePath}, #{scanCron}, #{createdAt})")
    int insert(MediaLibrary lib);
}