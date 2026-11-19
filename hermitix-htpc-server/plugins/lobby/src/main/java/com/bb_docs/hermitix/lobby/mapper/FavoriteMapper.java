package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.FavoriteRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** favorites mapper（同步实体，LWW + 软删）。 */
public interface FavoriteMapper {

    FavoriteRow selectByIdAndUser(@Param("id") String id, @Param("userId") long userId);

    int insert(FavoriteRow row);

    int update(FavoriteRow row);

    int insertTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    int updateTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    List<FavoriteRow> selectSnapshotByUser(@Param("userId") long userId, @Param("limit") int limit);
}
