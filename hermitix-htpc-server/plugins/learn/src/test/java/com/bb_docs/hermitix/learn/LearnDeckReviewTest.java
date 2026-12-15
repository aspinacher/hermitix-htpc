package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.learn.service.Sm2;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** LE-1/LE-2：卡组 CRUD + SM-2 简化调度语义（H2 真实迁移）。 */
class LearnDeckReviewTest {

    private LearnH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.learn.mapper.LearnMappers.all());
    }

    @Test
    @DisplayName("SM-2 简化：忘记/困难/正确/简单 四档调度语义")
    void sm2Grades() {
        LocalDateTime now = LocalDateTime.of(2026, 11, 21, 12, 0);
        // 新卡（interval=0）：正确 → interval=1
        Sm2.Schedule s2 = Sm2.next(250, 0, 2, now);
        assertEquals(250, s2.ease());
        assertEquals(1, s2.intervalDays());
        assertEquals(now.plusDays(1), s2.dueAt());
        // 忘记：interval 回 1、ease 降 20
        Sm2.Schedule s0 = Sm2.next(250, 10, 0, now);
        assertEquals(230, s0.ease());
        assertEquals(1, s0.intervalDays());
        // 困难：interval×1.2、ease-5
        Sm2.Schedule s1 = Sm2.next(250, 10, 1, now);
        assertEquals(245, s1.ease());
        assertEquals(12, s1.intervalDays());
        // 正确：interval×ease/100 = 10×2.5=25
        Sm2.Schedule s2b = Sm2.next(250, 10, 2, now);
        assertEquals(25, s2b.intervalDays());
        // 简单：ease+15、interval×ease/100×1.3
        Sm2.Schedule s3 = Sm2.next(250, 10, 3, now);
        assertEquals(265, s3.ease());
        assertEquals(34, s3.intervalDays());
        // ease 下限/上限
        assertEquals(130, Sm2.next(140, 5, 0, now).ease());
        assertEquals(350, Sm2.next(340, 5, 3, now).ease());
    }

    @Test
    @DisplayName("LE-1：卡组/卡片 CRUD 与到期队列")
    void deckAndReviewQueue() {
        DeckMapper decks = data.mapper(DeckMapper.class);
        CardMapper cards = data.mapper(CardMapper.class);
        Deck d = new Deck();
        d.setId(UUID.randomUUID().toString());
        d.setUserId("u1");
        d.setName("英语单词");
        d.setCreatedAt(LocalDateTime.now());
        decks.insert(d);

        LocalDateTime now = LocalDateTime.now();
        for (int i = 0; i < 3; i++) {
            Card c = new Card();
            c.setId(UUID.randomUUID().toString());
            c.setDeckId(d.getId());
            c.setUserId("u1");
            c.setFront("front-" + i);
            c.setBack("back-" + i);
            c.setEase(250);
            c.setIntervalDays(0);
            c.setDueAt(now.minusHours(i + 1)); // 全部到期
            c.setCreatedAt(now);
            cards.insert(c);
        }
        assertEquals(3, cards.countByDeck(d.getId(), "u1"));
        List<Card> due = cards.dueQueue("u1", now, 10);
        assertEquals(3, due.size());
        assertEquals("front-2", due.get(0).getFront(), "按 due_at 升序：最早到期的先出");
        assertTrue(cards.dueQueue("u2", now, 10).isEmpty(), "按用户隔离");

        // 评级后卡片到期时间推后 → 队列缩短
        Card first = due.get(0);
        Sm2.Schedule s = Sm2.next(first.getEase(), first.getIntervalDays(), 2, now);
        cards.updateSchedule(first.getId(), "u1", s.ease(), s.intervalDays(), s.dueAt());
        assertEquals(2, cards.dueQueue("u1", now, 10).size());
    }

    @Test
    @DisplayName("dueAt 秒截断：新建卡片即刻可见于复习队列（2026-12-16 dev01 MySQL 秒精度进位实证修复）")
    void dueAtTruncatedImmediatelyDue() throws Exception {
        LearnTestRouter rt = new LearnTestRouter();
        LearnEndpoints.register(rt, new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null));
        LearnTestExchange de = new LearnTestExchange("POST", "/api/learn/decks", Map.of(), "{\"name\":\"truncation-deck\"}");
        de.attr(LearnGuard.PRINCIPAL_ATTR, new Principal("u1", "u1", Set.of(), Set.of(), "test-device"));
        rt.route("POST", "/api/learn/decks").handler().handle(de);
        Deck deck = (Deck) de.captured().body();
        LearnTestExchange ce = new LearnTestExchange("POST", "/api/learn/decks/" + deck.getId() + "/cards",
                Map.of("id", deck.getId()), "{\"front\":\"truncation-front\",\"back\":\"truncation-back\"}");
        ce.attr(LearnGuard.PRINCIPAL_ATTR, new Principal("u1", "u1", Set.of(), Set.of(), "test-device"));
        rt.route("POST", "/api/learn/decks/{id}/cards").handler().handle(ce);
        Card created = (Card) ce.captured().body();
        assertNotNull(created);
        // 回归锁：dueAt 必须整秒——learn_card.due_at 是秒精度 TIMESTAMP，MySQL 对分数秒
        // 四舍五入（≥.5 进位），队列查询 due_at <= now 在进位边界前会短暂漏卡（dev01 实证）。
        assertEquals(0, created.getDueAt().getNano(), "dueAt 须截断到整秒");
        List<Card> due = data.mapper(CardMapper.class).dueQueue("u1", LocalDateTime.now(), 50);
        assertTrue(due.stream().anyMatch(c -> c.getId().equals(created.getId())), "新建卡片须即刻可见于复习队列");
    }
}
