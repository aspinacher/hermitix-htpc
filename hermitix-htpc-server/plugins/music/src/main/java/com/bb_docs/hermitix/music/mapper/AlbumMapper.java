package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.Album;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 专辑；SQL 见同包 AlbumMapper.xml。 */
public interface AlbumMapper {

    List<Album> findByArtist(@Param("artistId") String artistId);

    /** SEC-02：专辑可见性=请求者名下任一曲目落在该专辑（EXISTS 推导） */
    List<Album> findByArtistVisible(@Param("artistId") String artistId, @Param("userId") String userId);

    Album findById(@Param("id") String id);

    Album findByName(@Param("artistId") String artistId, @Param("name") String name);

    int insert(Album album);
}
