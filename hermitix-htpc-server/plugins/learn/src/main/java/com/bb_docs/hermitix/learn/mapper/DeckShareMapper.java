package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.DeckShare;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 卡组共享成员（LRN-17/G2）；SQL 见同包 DeckShareMapper.xml。
 * <p>调用纪律：一切方法的前置权限校验（属主/成员范围）在 DeckShareService 完成，
 * 本层只做数据面；共享范围校验通过前的跨用户读取一律不得触达。 */
public interface DeckShareMapper {

    /** 幂等 upsert（双方言单语句：INSERT ... ON DUPLICATE KEY UPDATE，唯一键 deck_id+user_id；
     * media V12 同型已在 H2 MODE=MySQL 实证）。命中已有行时复活为 active 并刷新 updated_at。 */
    int upsert(DeckShare share);

    /** 按 (deck, user) 查成员行；不存在返回 null。 */
    DeckShare findByDeckAndUser(@Param("deckId") String deckId, @Param("userId") String userId);

    /** 属主视图：卡组全部 active 成员行（按加入先后）。 */
    List<DeckShare> listByDeck(@Param("deckId") String deckId);

    /** 成员视图：我作为 active 成员的行（可见卡组来源之一）。 */
    List<DeckShare> listActiveByUser(@Param("userId") String userId);

    /** 取消共享：硬删（收回可见性）；调用方已做属主校验。 */
    int deleteByDeckAndUser(@Param("deckId") String deckId, @Param("userId") String userId);

    /** 属主删除卡组时级联删除共享行（收回可见性的兜底路径）。 */
    int deleteByDeck(@Param("deckId") String deckId);
}
