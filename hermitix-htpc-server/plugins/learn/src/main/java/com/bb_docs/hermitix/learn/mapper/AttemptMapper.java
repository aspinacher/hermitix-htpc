package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Attempt;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** AttemptMapper：learn_attempt 数据访问（G6 LMS E11；SQL 见同包 AttemptMapper.xml）。
 * <p>B1 数据层纪律：权限/归属校验在端点层完成（B2，G16 口径），本层只做数据面；
 * 软删（deleted_at）与 rev 乐观锁为端点层策略，本层只提供通用 CRUD + 唯一键读取。</p> */
public interface AttemptMapper {

    int insert(Attempt attempt);

    Attempt findById(@Param("id") String id);

    List<Attempt> listByExamIdAndUserId(@Param("examId") String examId, @Param("userId") String userId);

    /** LRN-10 L2：按用户全量尝试行（uk 含 attempt_no；督导端点按 exam 分组聚合 bestScore；
     *  软删过滤在端点层，本层如实返回）。 */
    List<Attempt> listByUserId(@Param("userId") String userId);

    int update(Attempt attempt);

    int deleteById(@Param("id") String id);
}
