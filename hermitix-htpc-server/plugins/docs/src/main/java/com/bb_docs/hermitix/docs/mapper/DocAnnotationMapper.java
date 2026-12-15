package com.bb_docs.hermitix.docs.mapper;

import com.bb_docs.hermitix.docs.model.DocAnnotation;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/**
 * 批注 mapper（OFF-14，docs_annotation；SQL 见同包 DocAnnotationMapper.xml）。
 * 用户隔离口径（架构卷3 §O5.5 硬规则）：列表/查重/更新强制带 user_id；
 * 行级操作（findById/softDelete）由端点层先做属主校验（不可见=不存在）。
 */
public interface DocAnnotationMapper {

    int insert(DocAnnotation annotation);

    DocAnnotation findById(@Param("id") String id);

    /** 重复创建检测（§O5.4：同 (user,doc,anchor) 重复创建 → 422）：同用户+同目标+同锚型+同锚（规范串）且未删。 */
    DocAnnotation findExisting(@Param("userId") String userId, @Param("docId") String docId,
                               @Param("blockDocId") String blockDocId,
                               @Param("anchorKind") String anchorKind, @Param("anchor") String anchor);

    /** 列表（属主+可选 doc/block 过滤；排除已删；updated_at DESC,id DESC 键集分页；cursor 两参可空）。 */
    List<DocAnnotation> listByUser(@Param("userId") String userId, @Param("docId") String docId,
                                   @Param("blockDocId") String blockDocId,
                                   @Param("cursorTs") LocalDateTime cursorTs, @Param("cursorId") String cursorId,
                                   @Param("limit") int limit);

    /** LWW 更新（§O5.4：不用 409 版本锁，双设备并发标注优先保可用）：覆盖锚/正文/色/解决态，rev=rev+1。 */
    int update(DocAnnotation annotation);

    /** 软删：置 deleted_at（仅当前未删的行生效——幂等守卫）。 */
    int softDelete(@Param("id") String id, @Param("deletedAt") LocalDateTime deletedAt);

    /** 到期批注（deleted_at <= deadline，全局；自动清理/手动触发共用）。 */
    List<DocAnnotation> listExpired(@Param("deadline") LocalDateTime deadline);

    /** 物理删（到期清理）。 */
    int deleteRow(@Param("id") String id);

    /** 文档彻底删级联（purge 时清该文档全部批注）。 */
    int deleteByDocId(@Param("docId") String docId);

    /** 块文档彻底删级联。 */
    int deleteByBlockDocId(@Param("blockDocId") String blockDocId);
}
