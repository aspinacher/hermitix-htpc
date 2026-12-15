package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.EmulatorProfileRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** emulator_profiles mapper（同步实体，LWW + 软删；arch/user_id/system_name 列以 schema-init 为准）。 */
public interface EmulatorProfileMapper {

    EmulatorProfileRow selectByIdAndUser(@Param("id") String id, @Param("userId") long userId);

    int insert(EmulatorProfileRow row);

    int update(EmulatorProfileRow row);

    int insertTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    int updateTombstone(@Param("id") String id, @Param("userId") long userId, @Param("version") long version);

    List<EmulatorProfileRow> selectSnapshotByUser(@Param("userId") long userId, @Param("limit") int limit);

    /** 本人未软删 profiles（GET /api/emulator-profiles）。 */
    List<EmulatorProfileRow> selectActiveByUser(@Param("userId") long userId);
}
