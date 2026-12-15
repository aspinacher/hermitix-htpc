package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.GameFullRow;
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

    // ---- V2 游戏域库端点（契约二/六节；GameFullRow 全列） ----

    /** 合并目录候选：全局（user_id IS NULL）+ 本人，deleted=0；system/source/q 过滤下推 SQL。 */
    List<GameFullRow> selectLibraryVisible(@Param("userId") long userId,
                                            @Param("system") String system,
                                            @Param("source") String source,
                                            @Param("like") String like);

    /** 单行全列（不限归属，可见性由服务层判定）。 */
    GameFullRow selectFullById(@Param("id") String id);

    /** 按 steam_appid 找未软删条目（本人优先，服务层先查本人再查全局）。 */
    GameFullRow selectBySteamAppidAndUser(@Param("appid") String appid, @Param("userId") long userId);

    GameFullRow selectBySteamAppidGlobal(@Param("appid") String appid);

    /** 全列插入（用户自建条目，含资产字段）。 */
    int insertFull(GameFullRow row);

    /** 本人条目全字段更新（null 字段由调用方以既有值合并，SQL 不做 COALESCE）。 */
    int updateFullUser(GameFullRow row);

    /** 全局条目全字段更新（管理侧；version+1）。 */
    int updateFullGlobal(GameFullRow row);

    /** 软删本人条目（version+1）。 */
    int softDeleteUser(@Param("id") String id, @Param("userId") long userId);

    /** 软删全局条目（version+1）。 */
    int softDeleteGlobal(@Param("id") String id);

    /** ROM 字段更新/清除（userId 为 null 且 global=true 时命中全局条目）。 */
    int updateRom(@Param("id") String id,
                  @Param("userId") Long userId,
                  @Param("global") boolean global,
                  @Param("romObjectKey") String romObjectKey,
                  @Param("romSha256") String romSha256,
                  @Param("romSize") Long romSize,
                  @Param("romFormat") String romFormat);
}
