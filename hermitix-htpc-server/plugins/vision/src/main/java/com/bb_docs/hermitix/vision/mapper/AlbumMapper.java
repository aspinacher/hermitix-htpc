package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Photo;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 相册；SQL 见同包 AlbumMapper.xml。 */
public interface AlbumMapper {

    List<Album> listByUser(@Param("userId") String userId);

    Album findById(@Param("id") String id);

    int insert(Album album);

    int delete(@Param("id") String id);

    /** VC-19：相册重命名 */
    int update(@Param("id") String id, @Param("name") String name);

    int deletePhotos(@Param("albumId") String albumId);

    /** 加入照片（归属唯一：album_id+photo_id） */
    int insertPhoto(@Param("id") String id, @Param("albumId") String albumId, @Param("photoId") String photoId);

    int deletePhoto(@Param("albumId") String albumId, @Param("photoId") String photoId);

    /** VC-18：删除照片时清除其在所有相册中的链接 */
    int deleteAlbumLinksByPhoto(@Param("photoId") String photoId);

    List<Photo> listPhotos(@Param("albumId") String albumId);
}
