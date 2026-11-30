package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.Artist;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 艺术家；SQL 见同包 ArtistMapper.xml。 */
public interface ArtistMapper {

    List<Artist> findAll();

    /** SEC-02：艺术家无 user_id（按名全局复用），端点可见性=请求者名下任一曲目挂其专辑下（EXISTS 推导） */
    List<Artist> findAllVisible(@Param("userId") String userId);

    Artist findByName(@Param("name") String name);

    Artist findById(@Param("id") String id);

    int insert(Artist artist);
}
