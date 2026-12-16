package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Submission;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** SubmissionMapper：learn_submission 数据访问（G6 LMS E08；SQL 见同包 SubmissionMapper.xml）。
 * <p>B1 数据层纪律：权限/归属校验在端点层完成（B2，G16 口径），本层只做数据面；
 * 软删（deleted_at）与 rev 乐观锁为端点层策略，本层只提供通用 CRUD + 唯一键读取。</p> */
public interface SubmissionMapper {

    int insert(Submission submission);

    Submission findById(@Param("id") String id);

    Submission findByAssignmentAndUserAndVersion(@Param("assignmentId") String assignmentId, @Param("userId") String userId, @Param("version") Integer version);

    List<Submission> listByAssignmentId(@Param("assignmentId") String assignmentId);

    /** LRN-10 L2：按用户全量提交行（uk 含 version；督导端点按 assignment 分组取最新版；
     *  软删过滤在端点层，本层如实返回）。 */
    List<Submission> listByUserId(@Param("userId") String userId);

    int update(Submission submission);

    int deleteById(@Param("id") String id);
}
