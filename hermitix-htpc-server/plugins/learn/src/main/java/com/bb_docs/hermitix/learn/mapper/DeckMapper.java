package com.bb_docs.hermitix.learn.mapper;

import com.bb_docs.hermitix.learn.model.Deck;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 卡组；SQL 见同包 DeckMapper.xml。G16 修复：按 id 的单卡组查询/写一律带 userId 归属过滤。 */
public interface DeckMapper {

    List<Deck> listByUser(@Param("userId") String userId);

    /** 按 id + 属主查询；非属主（或不存在）返回 null，调用方统一 404，不泄露存在性。 */
    Deck findByOwner(@Param("id") String id, @Param("userId") String userId);

    /** LRN-17/G2：共享范围校验通过后的跨用户读取（成员读卡组元数据）——G16 口径的唯一无 user_id
     *  过滤查询，仅允许 DeckShareService.requireVisible/visibleDecks 调用；其余场景一律 findByOwner。 */
    Deck findByIdPublic(@Param("id") String id);

    /** 第240轮：设/改空间密码（Argon2id 散列由服务层算好）。 */
    int setPassword(@Param("id") String id, @Param("passwordHash") String passwordHash);

    /** 第240轮：取消空间密码。 */
    int clearPassword(@Param("id") String id);

    int insert(Deck deck);

    int update(@Param("id") String id, @Param("userId") String userId, @Param("name") String name);

    int delete(@Param("id") String id, @Param("userId") String userId);

    /** 级联删卡也按 userId 过滤：只删属于该调用者的卡片。 */
    int deleteCards(@Param("deckId") String deckId, @Param("userId") String userId);
}
