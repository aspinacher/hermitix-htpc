package com.bb_docs.hermitix.lobby.mapper;

import com.bb_docs.hermitix.lobby.model.RoomRow;
import org.apache.ibatis.annotations.Param;

import java.time.Instant;
import java.util.List;

/** rooms mapper（C1 房间生命周期；惰性回收经 endStaleRooms 在端点访问时触发，不起定时器）。 */
public interface RoomMapper {

    int insert(RoomRow row);

    RoomRow selectByCode(@Param("code") String code);

    RoomRow selectById(@Param("id") String id);

    /** 本人参与（host 或 guest）且未结束的房间列表。 */
    List<RoomRow> selectActiveByUser(@Param("userId") long userId);

    /** guest 进/离房：guestId 置位或清空，同时置 status。 */
    int updateGuest(@Param("id") String id, @Param("guestId") Long guestId, @Param("status") String status);

    int updateStatus(@Param("id") String id, @Param("status") String status);

    int updateReady(@Param("id") String id, @Param("hostReady") boolean hostReady, @Param("guestReady") boolean guestReady);

    int touchHeartbeat(@Param("id") String id);

    /** 惰性回收：last_heartbeat_at 早于 cutoff 且未结束的房间置 ended（C2）。 */
    int endStaleRooms(@Param("cutoff") Instant cutoff);
}
