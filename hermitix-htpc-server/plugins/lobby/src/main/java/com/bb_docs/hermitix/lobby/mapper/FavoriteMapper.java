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

    /** 按 (game_id, user_id) 查收藏行（含墓碑；幂等收藏/取消复用）。 */
    FavoriteRow selectByGameAndUser(@Param("gameId") String gameId, @Param("userId") long userId);

    /** 本人全部收藏行（含墓碑；前端按 deleted 过滤，契约三 GET /api/favorites）。 */
    List<FavoriteRow> selectAllByUser(@Param("userId") long userId);
}
