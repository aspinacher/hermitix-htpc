package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.MediaMetadata;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;
import org.apache.ibatis.annotations.Update;

public interface MediaMetadataMapper {

    @Select("SELECT * FROM media_metadata WHERE item_id = #{itemId}")
    MediaMetadata findByItemId(@Param("itemId") String itemId);

    @Select("SELECT * FROM media_metadata WHERE tmdb_id = #{tmdbId} LIMIT 1")
    MediaMetadata findByTmdbId(@Param("tmdbId") long tmdbId);

    @Insert("INSERT INTO media_metadata (item_id, tmdb_id, douban_id, title_cn, title_en, overview, "
            + "poster_url, backdrop_url, release_date, rating, genres, cast_names, director, country, "
            + "runtime, updated_at) VALUES (#{itemId}, #{tmdbId}, #{doubanId}, #{titleCn}, #{titleEn}, "
            + "#{overview}, #{posterUrl}, #{backdropUrl}, #{releaseDate}, #{rating}, #{genres}, "
            + "#{castNames}, #{director}, #{country}, #{runtime}, #{updatedAt})")
    int insert(MediaMetadata meta);

    @Update("UPDATE media_metadata SET tmdb_id = #{tmdbId}, douban_id = #{doubanId}, title_cn = #{titleCn}, "
            + "title_en = #{titleEn}, overview = #{overview}, poster_url = #{posterUrl}, "
            + "backdrop_url = #{backdropUrl}, release_date = #{releaseDate}, rating = #{rating}, "
            + "genres = #{genres}, cast_names = #{castNames}, director = #{director}, country = #{country}, "
            + "runtime = #{runtime}, updated_at = #{updatedAt} WHERE item_id = #{itemId}")
    int update(MediaMetadata meta);
}