package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Lesson;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/** LessonMapper：learn_lesson 数据访问（G6 LMS E03；SQL 见同包 LessonMapper.xml）。
 * <p>B1 数据层纪律：权限/归属校验在端点层完成（B2，G16 口径），本层只做数据面；
 * 软删（deleted_at）与 rev 乐观锁为端点层策略，本层只提供通用 CRUD + 唯一键读取。</p> */
public interface LessonMapper {

    int insert(Lesson lesson);

    Lesson findById(@Param("id") String id);

    List<Lesson> listByChapterId(@Param("chapterId") String chapterId);

    List<Lesson> listByCourseId(@Param("courseId") String courseId);

    /** B-16 LRN-19 增量同步 feed：updated_at > since（since=null → 全量行）；软删行同样返回，tombstone 归类在端点层。 */
    List<Lesson> listUpdatedAfter(@Param("since") LocalDateTime since);

    int update(Lesson lesson);

    int deleteById(@Param("id") String id);
}
