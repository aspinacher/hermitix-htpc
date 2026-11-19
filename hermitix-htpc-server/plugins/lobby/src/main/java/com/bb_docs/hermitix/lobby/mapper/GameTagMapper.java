package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.GameTagRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/**
 * game_tags mapper（关联实体，键 (game_id, tag_id)，无独立 id）。
 * 版本策略：服务端单调自增（应用即 +1、复活 deleted=0）——客户端 LWW 在本实体不适用，偏离已在 04 §5 备案。
 */
public interface GameTagMapper {

    GameTagRow select(@Param("gameId") String gameId, @Param("tagId") String tagId);

    int insert(@Param("gameId") String gameId, @Param("tagId") String tagId, @Param("deleted") boolean deleted);

    int update(@Param("gameId") String gameId,
               @Param("tagId") String tagId,
               @Param("version") long version,
               @Param("deleted") boolean deleted);

    /** 快照：经 tags.user_id 传导租户（join tags）。 */
    List<GameTagRow> selectSnapshotByTagUser(@Param("userId") long userId, @Param("limit") int limit);
}
