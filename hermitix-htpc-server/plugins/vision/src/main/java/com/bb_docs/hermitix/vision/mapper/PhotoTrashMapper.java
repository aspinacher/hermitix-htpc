package com.bb_docs.hermitix.vision.mapper;

import com.bb_docs.hermitix.vision.model.Photo;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/** 照片回收站（VIS-35）；SQL 见同包 PhotoTrashMapper.xml。软删只翻 deleted_at/purge_after 列。 */
public interface PhotoTrashMapper {

    /** 软删：置 deleted_at/purge_after（仅当前未删的行生效——幂等守卫）。 */
    int trash(@Param("id") String id, @Param("deletedAt") LocalDateTime deletedAt, @Param("purgeAfter") LocalDateTime purgeAfter);

    /** 还原：清软删两列（仅当前已删的行生效）。 */
    int restore(@Param("id") String id);

    /** 单张在回收站的照片（还原/彻底删的存在性与属主校验）；不存在或未删 → null。 */
    Photo findTrashed(@Param("id") String id);

    /** 批量取在回收站的照片（批量还原一次查回，避免 N+1）；只返回存在且已删的。 */
    List<Photo> findTrashedByIds(@Param("ids") List<String> ids);

    /** 回收站列表（属主作用域；deleted_at 倒序分页）。 */
    List<Photo> listTrashed(@Param("userId") String userId, @Param("limit") int limit, @Param("offset") int offset);

    /** 回收站计数（属主作用域）。 */
    long countTrashed(@Param("userId") String userId);

    /** 用户全部在回收站的照片（清空回收站用；不分页）。 */
    List<Photo> listTrashedByUser(@Param("userId") String userId);

    /** 到期照片（purge_after <= now，全局；自动清理/手动触发共用）。 */
    List<Photo> listExpired(@Param("now") LocalDateTime now);

    /** COM-05 B3：T-1 预警窗口项（from < purge_after <= to，全局；域侧清理调度器发 TrashPurgeSoon 用）。 */
    List<Photo> listPurgeSoon(@Param("from") LocalDateTime from, @Param("to") LocalDateTime to);
}
