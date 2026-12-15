package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.GameTagRow;
import com.bb_docs.hermitix.lobby.model.GameTagView;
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

    /** 本人全部活跃关联的展示视图（列表富化 [{id,name}]，join tags 过滤墓碑）。 */
    List<GameTagView> selectActiveViewsByUser(@Param("userId") long userId);

    /** 某游戏的全部活跃关联 tagId（游戏软删级联 + journal 用）。 */
    List<String> selectActiveTagIdsByGame(@Param("gameId") String gameId);

    /** 某游戏的全部关联行（含墓碑；级联软删前的 journal 版本来源）。 */
    List<GameTagRow> selectByGame(@Param("gameId") String gameId);

    /** 某标签的全部关联行（含墓碑；删标签级联前的 journal 版本来源）。 */
    List<GameTagRow> selectByTag(@Param("tagId") String tagId);

    /** 级联软删：某游戏的全部关联置 deleted=TRUE、version 单调 +1。 */
    int softDeleteByGame(@Param("gameId") String gameId);

    /** 级联软删：某标签的全部关联置 deleted=TRUE、version 单调 +1。 */
    int softDeleteByTag(@Param("tagId") String tagId);
}
