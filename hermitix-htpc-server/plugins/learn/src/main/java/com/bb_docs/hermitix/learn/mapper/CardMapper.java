package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Card;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 卡片；SQL 见同包 CardMapper.xml。G16 修复：全部按 id 的查询/写一律带 userId 归属过滤。 */
public interface CardMapper {

    /** 卡组内卡片列表：同时校验 deck 归属与卡片归属（deck_id + user_id 双过滤）。 */
    List<Card> listByDeck(@Param("deckId") String deckId, @Param("userId") String userId);

    /** LRN-17/G2 共享读取：卡组卡片内容（无 user_id 过滤）——仅允许在端点层已校验
     *  「调用者是属主或 active 成员」之后调用（DeckShareService.requireVisible）；
     *  这是 G16「全部按 userId 过滤」口径的唯一例外点，共享不改复习归属。 */
    List<Card> listByDeckShared(@Param("deckId") String deckId);

    /** 按 id + 属主查询；非属主（或不存在）返回 null，调用方统一 404，不泄露存在性。 */
    Card findById(@Param("id") String id, @Param("userId") String userId);

    int insert(Card card);

    int update(@Param("id") String id, @Param("userId") String userId,
               @Param("front") String front, @Param("back") String back);

    int delete(@Param("id") String id, @Param("userId") String userId);

    /** 复习队列：该用户全部到期卡片（due_at <= now），按到期时间升序 */
    List<Card> dueQueue(@Param("userId") String userId, @Param("now") java.time.LocalDateTime now, @Param("limit") int limit);

    /** 调度更新（SM-2 简化）；带 userId 归属过滤，非属主更新 0 行。 */
    int updateSchedule(@Param("id") String id, @Param("userId") String userId, @Param("ease") int ease,
                       @Param("intervalDays") int intervalDays, @Param("dueAt") java.time.LocalDateTime dueAt);

    long countByDeck(@Param("deckId") String deckId, @Param("userId") String userId);
}
