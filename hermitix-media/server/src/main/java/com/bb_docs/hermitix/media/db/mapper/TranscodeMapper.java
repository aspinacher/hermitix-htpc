package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.TranscodeTask;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;
import org.apache.ibatis.annotations.Update;

import java.util.List;

public interface TranscodeMapper {

    @Select("SELECT * FROM transcode_task WHERE id = #{id}")
    TranscodeTask findById(@Param("id") String id);

    @Select("SELECT * FROM transcode_task WHERE item_id = #{itemId} ORDER BY created_at DESC")
    List<TranscodeTask> findByItem(@Param("itemId") String itemId);

    @Select("SELECT * FROM transcode_task WHERE status = 'pending' ORDER BY created_at ASC")
    List<TranscodeTask> findPending();

    /** 待处理任务中最早的一个 id（供原子认领） */
    @Select("SELECT id FROM transcode_task WHERE status = 'pending' ORDER BY created_at ASC LIMIT 1")
    String firstPendingId();

    /**
     * 原子认领：仅当任务仍为 pending 时置为 running。
     * 返回受影响行数；多 worker 并发时只有一方能抢到（=1），避免同一任务被双份处理。
     */
    @Update("UPDATE transcode_task SET status = 'running', progress = 5 WHERE id = #{id} AND status = 'pending'")
    int claim(@Param("id") String id);

    @Select("SELECT COUNT(*) FROM transcode_task WHERE status IN ('pending','running')")
    long countActive();

    @Insert("INSERT INTO transcode_task (id, item_id, profile, status, progress, created_at) "
            + "VALUES (#{id}, #{itemId}, #{profile}, #{status}, #{progress}, #{createdAt})")
    int insert(TranscodeTask t);

    @Update("UPDATE transcode_task SET status = #{status}, progress = #{progress}, output_key = #{outputKey}, "
            + "error_msg = #{errorMsg}, finished_at = #{finishedAt} WHERE id = #{id}")
    int updateResult(TranscodeTask t);

    @Update("UPDATE transcode_task SET status = #{status}, progress = #{progress} WHERE id = #{id}")
    int updateProgress(@Param("id") String id,
                       @Param("status") String status,
                       @Param("progress") int progress);
}