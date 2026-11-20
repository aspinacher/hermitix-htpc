package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Card;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 卡片；SQL 见同包 CardMapper.xml。 */
public interface CardMapper {

    List<Card> listByDeck(@Param("deckId") String deckId);

    Card findById(@Param("id") String id);

    int insert(Card card);

    int update(@Param("id") String id, @Param("front") String front, @Param("back") String back);

    int delete(@Param("id") String id);

    /** 复习队列：该用户全部到期卡片（due_at <= now），按到期时间升序 */
    List<Card> dueQueue(@Param("userId") String userId, @Param("now") java.time.LocalDateTime now, @Param("limit") int limit);

    /** 调度更新（SM-2 简化） */
    int updateSchedule(@Param("id") String id, @Param("ease") int ease,
                       @Param("intervalDays") int intervalDays, @Param("dueAt") java.time.LocalDateTime dueAt);

    long countByDeck(@Param("deckId") String deckId);
}
