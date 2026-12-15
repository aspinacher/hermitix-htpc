package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.LessonProgress;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** LessonProgressMapper：learn_lesson_progress 数据访问（G6 LMS E06；SQL 见同包 LessonProgressMapper.xml）。
 * <p>B1 数据层纪律：权限/归属校验在端点层完成（B2，G16 口径），本层只做数据面；
 * 软删（deleted_at）与 rev 乐观锁为端点层策略，本层只提供通用 CRUD + 唯一键幂等 upsert。</p> */
public interface LessonProgressMapper {

    int insert(LessonProgress lessonProgress);

    LessonProgress findById(@Param("id") String id);

    LessonProgress findByEnrollmentAndLesson(@Param("enrollmentId") String enrollmentId, @Param("lessonId") String lessonId);

    List<LessonProgress> listByEnrollmentId(@Param("enrollmentId") String enrollmentId);

    /** 幂等 upsert（双方言单语句：INSERT ... ON DUPLICATE KEY UPDATE，V4 DeckShareMapper 同型 H2 实证）；
     *  命中唯一键已有行时按设计语义更新并刷新 updated_at/rev。 */
    int upsert(LessonProgress lessonProgress);

    int update(LessonProgress lessonProgress);

    int deleteById(@Param("id") String id);
}
