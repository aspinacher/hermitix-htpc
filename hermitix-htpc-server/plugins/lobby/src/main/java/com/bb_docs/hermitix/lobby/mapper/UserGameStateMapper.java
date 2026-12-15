package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.UserGameStateRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** user_game_state mapper（每用户游戏状态；契约 C8：不写 sync_journal）。 */
public interface UserGameStateMapper {

    UserGameStateRow select(@Param("userId") long userId, @Param("gameId") String gameId);

    List<UserGameStateRow> selectByUser(@Param("userId") long userId);

    int insert(UserGameStateRow row);

    /** 全字段更新（status/version/updated_at；调用方先读后写合并）。 */
    int update(UserGameStateRow row);

    /** 游玩累计：play_seconds 原子累加、last_played_at=now、unplayed→playing、version+1。 */
    int addPlay(@Param("userId") long userId, @Param("gameId") String gameId, @Param("seconds") long seconds);
}
