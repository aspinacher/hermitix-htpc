package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.DeviceRow;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** devices mapper（A7/A9 设备注册与覆盖；契约 C8：不写 sync_journal）。 */
public interface DeviceMapper {

    DeviceRow selectById(@Param("id") String id);

    List<DeviceRow> selectByUser(@Param("userId") long userId);

    List<DeviceRow> selectAll();

    int insert(DeviceRow row);

    int update(DeviceRow row);

    /** 上报已缓存 core：整体替换 cached_cores JSON（A9）。 */
    int updateCachedCores(@Param("id") String id, @Param("userId") long userId, @Param("cachedCores") String cachedCores);

    int deleteByIdAndUser(@Param("id") String id, @Param("userId") long userId);
}
