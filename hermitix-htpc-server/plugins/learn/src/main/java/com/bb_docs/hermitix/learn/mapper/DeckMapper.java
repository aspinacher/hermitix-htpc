package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Deck;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 卡组；SQL 见同包 DeckMapper.xml。 */
public interface DeckMapper {

    List<Deck> listByUser(@Param("userId") String userId);

    Deck findById(@Param("id") String id);

    int insert(Deck deck);

    int update(@Param("id") String id, @Param("name") String name);

    int delete(@Param("id") String id);

    int deleteCards(@Param("deckId") String deckId);
}
