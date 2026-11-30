package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.GameRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** games mapper（同步实体 + 管理员目录台；LWW/软删逻辑在 Java 侧编排，SQL 保持方言中立）。 */
public interface GameMapper {

    GameRow selectById(@Param("id") String id);

    GameRow selectByIdAndUser(@Param("id") String id, @Param("userId") long userId);

    int insertUserGame(GameRow row);

    int updateUserGame(GameRow row);

    int insertTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    int updateTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    /** 管理员全局目录条目（user_id NULL）。 */
    int insertGlobal(GameRow row);

    int updateGlobal(@Param("id") String id,
                     @Param("title") String title,
                     @Param("normalizedTitle") String normalizedTitle,
                     @Param("summary") String summary,
                     @Param("releaseDate") String releaseDate,
                     @Param("coverUrl") String coverUrl,
                     @Param("rating") Double rating);

    GameRow selectGlobalById(@Param("id") String id);

    List<GameRow> selectAdminList(@Param("like") String like, @Param("limit") int limit);

    /** 同步快照：管理员全局目录 + 请求者自己的游戏，不包含其他租户私有条目。 */
    List<GameRow> selectSnapshotVisible(@Param("userId") long userId, @Param("limit") int limit);

    // 返回 long：与 XML resultType="long" 对齐（避免 MyBatis 代理 Long→Integer CCE）
    long countById(@Param("id") String id);
}
