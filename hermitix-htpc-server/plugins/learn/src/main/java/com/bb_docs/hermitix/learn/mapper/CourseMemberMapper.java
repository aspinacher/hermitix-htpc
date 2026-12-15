package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.CourseMember;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** CourseMemberMapper：learn_course_member 数据访问（G6 LMS E17；SQL 见同包 CourseMemberMapper.xml）。
 * <p>B1 数据层纪律：权限/归属校验在端点层完成（B2，G16 口径），本层只做数据面；
 * 软删（deleted_at）与 rev 乐观锁为端点层策略，本层只提供通用 CRUD + 唯一键幂等 upsert。</p> */
public interface CourseMemberMapper {

    int insert(CourseMember courseMember);

    CourseMember findById(@Param("id") String id);

    CourseMember findByCourseAndUser(@Param("courseId") String courseId, @Param("userId") String userId);

    List<CourseMember> listByCourseId(@Param("courseId") String courseId);

    List<CourseMember> listByUserId(@Param("userId") String userId);

    /** 幂等 upsert（双方言单语句：INSERT ... ON DUPLICATE KEY UPDATE，V4 DeckShareMapper 同型 H2 实证）；
     *  命中唯一键已有行时按设计语义更新并刷新 updated_at/rev。 */
    int upsert(CourseMember courseMember);

    int update(CourseMember courseMember);

    int deleteById(@Param("id") String id);
}
