package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Exam;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** ExamMapper：learn_exam 数据访问（G6 LMS E09；SQL 见同包 ExamMapper.xml）。
 * <p>B1 数据层纪律：权限/归属校验在端点层完成（B2，G16 口径），本层只做数据面；
 * 软删（deleted_at）与 rev 乐观锁为端点层策略，本层只提供通用 CRUD + 唯一键读取。</p> */
public interface ExamMapper {

    int insert(Exam exam);

    Exam findById(@Param("id") String id);

    List<Exam> listByCourseId(@Param("courseId") String courseId);

    int update(Exam exam);

    int deleteById(@Param("id") String id);
}
