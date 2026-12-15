package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Assignment;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** AssignmentMapper：learn_assignment 数据访问（G6 LMS E07；SQL 见同包 AssignmentMapper.xml）。
 * <p>B1 数据层纪律：权限/归属校验在端点层完成（B2，G16 口径），本层只做数据面；
 * 软删（deleted_at）与 rev 乐观锁为端点层策略，本层只提供通用 CRUD + 唯一键读取。</p> */
public interface AssignmentMapper {

    int insert(Assignment assignment);

    Assignment findById(@Param("id") String id);

    List<Assignment> listByCourseId(@Param("courseId") String courseId);

    int update(Assignment assignment);

    int deleteById(@Param("id") String id);
}
