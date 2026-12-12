package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.TranscodeTask;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 转码任务；SQL 见同包 TranscodeMapper.xml（U-3：mapper XML 为主）。 */
public interface TranscodeMapper {

    TranscodeTask findById(@Param("id") String id);

    List<TranscodeTask> findByItem(@Param("itemId") String itemId);

    List<TranscodeTask> findPending();

/** ㊿+33轮：按用户列任务（网页版任务列表；最新优先）。 */
List<TranscodeTask> listByUser(@Param("userId") String userId, @Param("limit") int limit);

    /** 待处理任务中最早的一个 id（供原子认领） */
    String firstPendingId();

    /**
     * 原子认领：仅当任务仍为 pending 时置为 running。
     * 返回受影响行数；多 worker 并发时只有一方能抢到（=1），避免同一任务被双份处理。
     */
    int claim(@Param("id") String id);

    long countActive();

    int insert(TranscodeTask t);

    int updateResult(TranscodeTask t);

    int updateProgress(@Param("id") String id,
                       @Param("status") String status,
                       @Param("progress") int progress);

    /** SE-9 打磨：删媒体级联取消 pending/running 任务（标记 failed=deleted） */
    int cancelByItem(@Param("itemId") String itemId);

    /** Q-P24: cancel by task id (only while pending/running; terminal states return 0 -> endpoint is idempotent). */
    int cancelById(@Param("id") String id);
}
