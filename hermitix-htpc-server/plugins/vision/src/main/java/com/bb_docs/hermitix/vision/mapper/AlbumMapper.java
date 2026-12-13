package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Photo;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 相册；SQL 见同包 AlbumMapper.xml。 */
public interface AlbumMapper {

    List<Album> listByUser(@Param("userId") String userId);

    Album findById(@Param("id") String id);

    /** 第233轮：含存储绑定的相册（新建回读）。 */
    Album findByIdWithStorage(@Param("id") String id);

    int insert(Album album);

    /** 第238轮：设/改空间密码（Argon2id 散列由服务层算好传入）。 */
    int setPassword(@Param("id") String id, @Param("passwordHash") String passwordHash);

    /** 第238轮：取消空间密码。 */
    int clearPassword(@Param("id") String id);

    /** 第233轮：相册存储绑定（新建时选存储；留空=域默认）。 */
    int updateStorage(@Param("id") String id, @Param("storageProfileId") String storageProfileId, @Param("storagePrefix") String storagePrefix);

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
