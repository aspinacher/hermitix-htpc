package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.TagRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** tags mapper（同步实体，LWW + 软删；策略 B：标签字典多端一致）。 */
public interface TagMapper {

    TagRow selectByIdAndUser(@Param("id") String id, @Param("userId") long userId);

    Long selectUserIdById(@Param("id") String id);

    int insert(TagRow row);

    int update(TagRow row);

    int insertTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    int updateTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    List<TagRow> selectSnapshotByUser(@Param("userId") long userId, @Param("limit") int limit);

    /** 本人未软删标签（GET /api/tags）。 */
    List<TagRow> selectActiveByUser(@Param("userId") long userId);
}
