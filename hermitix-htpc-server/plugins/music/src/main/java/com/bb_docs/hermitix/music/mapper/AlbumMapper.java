package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.Album;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 专辑；SQL 见同包 AlbumMapper.xml。 */
public interface AlbumMapper {

    List<Album> findByArtist(@Param("artistId") String artistId);

    Album findById(@Param("id") String id);

    Album findByName(@Param("artistId") String artistId, @Param("name") String name);

    int insert(Album album);
}
