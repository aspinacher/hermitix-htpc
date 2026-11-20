package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.Artist;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 艺术家；SQL 见同包 ArtistMapper.xml。 */
public interface ArtistMapper {

    List<Artist> findAll();

    Artist findByName(@Param("name") String name);

    Artist findById(@Param("id") String id);

    int insert(Artist artist);
}
