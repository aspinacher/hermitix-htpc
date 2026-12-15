package com.bb_docs.hermitix.docs.mapper;

import com.bb_docs.hermitix.docs.model.BlockDoc;
import com.bb_docs.hermitix.docs.model.DocItem;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/**
 * 回收站 mapper（OFF-25；SQL 见同包 DocTrashMapper.xml）。
 * 两实体族：docs_document（DocItem）与 docs_block_doc（BlockDoc）；软删只翻 deleted_at/purge_after 两列，
 * 行与关联（标签/批注）原样保留（还原回原位的前提，形态对齐 vision PhotoTrashMapper）。
 * 物理删行复用 DocMapper.delete / BlockDocMapper.delete（彻底删路径专用）。
 */
public interface DocTrashMapper {

    // ---------- docs_document ----------

    /** 软删：置 deleted_at/purge_after（仅当前未删的行生效——幂等守卫）。 */
    int trashDoc(@Param("id") String id, @Param("deletedAt") LocalDateTime deletedAt,
                 @Param("purgeAfter") LocalDateTime purgeAfter);

    /** 还原：清软删两列（仅当前已删的行生效）。 */
    int restoreDoc(@Param("id") String id);

    DocItem findDoc(@Param("id") String id);

    /** 回收站列表（属主作用域；deleted_at 倒序分页）。 */
    List<DocItem> listTrashedDocs(@Param("userId") String userId, @Param("limit") int limit,
                                  @Param("offset") int offset);

    long countTrashedDocs(@Param("userId") String userId);

    List<DocItem> listTrashedDocsByUser(@Param("userId") String userId);

    /** 到期文档（deleted_at <= deadline，全局；自动清理/手动触发共用）。 */
    List<DocItem> listExpiredDocs(@Param("deadline") LocalDateTime deadline);

    // ---------- docs_block_doc ----------

    int trashBlock(@Param("id") String id, @Param("deletedAt") LocalDateTime deletedAt,
                   @Param("purgeAfter") LocalDateTime purgeAfter);

    int restoreBlock(@Param("id") String id);

    BlockDoc findBlock(@Param("id") String id);

    List<BlockDoc> listTrashedBlocks(@Param("userId") String userId, @Param("limit") int limit,
                                     @Param("offset") int offset);

    long countTrashedBlocks(@Param("userId") String userId);

    List<BlockDoc> listTrashedBlocksByUser(@Param("userId") String userId);

    List<BlockDoc> listExpiredBlocks(@Param("deadline") LocalDateTime deadline);
}
