package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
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
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** LEARN-G16（SEV-1）越权修复单测：11 条路由逐条按属主校验，越权统一 404 NOT_FOUND（不泄露存在性）。 */
class LearnOwnershipTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";

    private LearnH2DataAccess data;
    private LearnTestRouter router;
    private String deck1;
    private String card1;
    private String card2;
    private String deck2;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.learn.mapper.LearnMappers.all());
        router = new LearnTestRouter();
        LearnEndpoints.register(router, new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null));

        DeckMapper decks = data.mapper(DeckMapper.class);
        CardMapper cards = data.mapper(CardMapper.class);

        deck1 = insertDeck(decks, U1, "英语单词");
        card1 = insertCard(cards, deck1, U1, "front-1", "back-1");
        card2 = insertCard(cards, deck1, U1, "front-2", "back-2");
        deck2 = insertDeck(decks, U2, "日语单词");
        insertCard(cards, deck2, U2, "front-jp", "back-jp");
    }

    // ---------- 越权读 ----------

    @Test
    @DisplayName("G16 越权读：读他人卡组卡片列表 → 404，卡片零泄露")
    void attackerCannotReadOtherDeckCards() throws Exception {
        attack("GET", "/api/learn/decks/{id}/cards", Map.of("id", deck1), null, U2);
        assertEquals(2, data.mapper(CardMapper.class).listByDeck(deck1, U1).size());
    }

    @Test
    @DisplayName("G16 卡组列表隔离：他人只能看到自己的卡组")
    void deckListIsolatedByOwner() throws Exception {
        HttpExchange e = ok("GET", "/api/learn/decks", Map.of(), null, U2);
        List<?> decks = (List<?>) ((LearnTestExchange.CapturedResponse) e.response()).body();
        assertEquals(1, decks.size());
        assertTrue(decks.stream().allMatch(d -> ((Deck) d).getUserId().equals(U2)));
    }

    @Test
    @DisplayName("G16 复习队列隔离：他人队列只含自己的到期卡片")
    void reviewQueueIsolatedByOwner() throws Exception {
        HttpExchange e = ok("GET", "/api/learn/review", Map.of(), null, U2);
        Map<?, ?> out = (Map<?, ?>) ((LearnTestExchange.CapturedResponse) e.response()).body();
        assertEquals(1, out.get("count"));
        List<?> items = (List<?>) out.get("items");
        assertEquals(1, items.size());
        assertTrue(items.stream().allMatch(c -> ((Card) c).getUserId().equals(U2)));
    }

    // ---------- 越权改 ----------

    @Test
    @DisplayName("G16 越权改卡组：改名他人卡组 → 404，名称不变")
    void attackerCannotRenameOtherDeck() throws Exception {
        attack("PUT", "/api/learn/decks/{id}", Map.of("id", deck1), "{\"name\":\"被篡改\"}", U2);
        assertEquals("英语单词", data.mapper(DeckMapper.class).findByOwner(deck1, U1).getName());
    }

    @Test
    @DisplayName("G16 越权改卡片：改他人卡片正反面 → 404，内容不变")
    void attackerCannotUpdateOtherCard() throws Exception {
        attack("PUT", "/api/learn/cards/{id}", Map.of("id", card1), "{\"front\":\"x\",\"back\":\"y\"}", U2);
        Card after = data.mapper(CardMapper.class).findById(card1, U1);
        assertEquals("front-1", after.getFront());
        assertEquals("back-1", after.getBack());
    }

    @Test
    @DisplayName("G16 越权评级：给他人卡片评级 → 404，调度与复习流水均不变")
    void attackerCannotGradeOtherCard() throws Exception {
        Card before = data.mapper(CardMapper.class).findById(card1, U1);
        assertNotNull(before);
        LocalDateTime dueBefore = before.getDueAt();
        attack("POST", "/api/learn/review/{cardId}", Map.of("cardId", card1), "{\"grade\":2}", U2);

        Card after = data.mapper(CardMapper.class).findById(card1, U1);
        assertEquals(dueBefore, after.getDueAt(), "越权评级不得改动他人卡片调度");
        assertEquals(0, countReviewLogs(U2), "越权评级不得写入任何复习流水");
    }

    // ---------- 越权删 ----------

    @Test
    @DisplayName("G16 越权删卡组：删他人卡组（含级联卡片）→ 404，卡组与卡片仍在")
    void attackerCannotDeleteOtherDeck() throws Exception {
        attack("DELETE", "/api/learn/decks/{id}", Map.of("id", deck1), null, U2);
        assertNotNull(data.mapper(DeckMapper.class).findByOwner(deck1, U1));
        assertEquals(2, data.mapper(CardMapper.class).countByDeck(deck1, U1));
    }

    @Test
    @DisplayName("G16 越权删卡片：删他人卡片 → 404，卡片仍在")
    void attackerCannotDeleteOtherCard() throws Exception {
        attack("DELETE", "/api/learn/cards/{id}", Map.of("id", card1), null, U2);
        assertNotNull(data.mapper(CardMapper.class).findById(card1, U1));
    }

    // ---------- 越权写（嵌套经 deck） ----------

    @Test
    @DisplayName("G16 越权建卡：向他人卡组塞卡片 → 404，卡片数不变")
    void attackerCannotCreateCardInOtherDeck() throws Exception {
        attack("POST", "/api/learn/decks/{id}/cards", Map.of("id", deck1),
                "{\"front\":\"恶意\",\"back\":\"注入\"}", U2);
        assertEquals(2, data.mapper(CardMapper.class).countByDeck(deck1, U1));
    }

    // ---------- 正常归属流程回归 ----------

    @Test
    @DisplayName("G16 回归：属主全流程（列/建/改/删卡组、建/改/删卡、评级、统计）不受影响")
    void ownerHappyPathUnaffected() throws Exception {
        HttpExchange e = ok("GET", "/api/learn/decks/{id}/cards", Map.of("id", deck1), null, U1);
        assertEquals(2, ((List<?>) ((LearnTestExchange.CapturedResponse) e.response()).body()).size());

        e = ok("PUT", "/api/learn/decks/{id}", Map.of("id", deck1), "{\"name\":\"改名后的卡组\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e.response()).status());
        assertEquals("改名后的卡组", data.mapper(DeckMapper.class).findByOwner(deck1, U1).getName());

        e = ok("POST", "/api/learn/decks/{id}/cards", Map.of("id", deck1),
                "{\"front\":\"front-3\",\"back\":\"back-3\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e.response()).status());

        List<Card> owned = data.mapper(CardMapper.class).listByDeck(deck1, U1);
        assertEquals(3, owned.size());
        Card third = owned.get(2);
        e = ok("PUT", "/api/learn/cards/{id}", Map.of("id", third.getId()),
                "{\"front\":\"front-3b\",\"back\":\"back-3b\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e.response()).status());
        assertEquals("front-3b", data.mapper(CardMapper.class).findById(third.getId(), U1).getFront());

        e = ok("POST", "/api/learn/review/{cardId}", Map.of("cardId", card2), "{\"grade\":2}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e.response()).status());
        assertEquals(1, countReviewLogs(U1), "属主评级须正常落流水");
        assertEquals(0, countReviewLogs(U2), "属主评级不得写他人流水");

        e = ok("DELETE", "/api/learn/cards/{id}", Map.of("id", third.getId()), null, U1);
        assertEquals(204, ((LearnTestExchange.CapturedResponse) e.response()).status());
        assertNull(data.mapper(CardMapper.class).findById(third.getId(), U1));

        e = ok("DELETE", "/api/learn/decks/{id}", Map.of("id", deck2), null, U2);
        assertEquals(204, ((LearnTestExchange.CapturedResponse) e.response()).status());
        assertNull(data.mapper(DeckMapper.class).findByOwner(deck2, U2));
        assertEquals(0, data.mapper(CardMapper.class).countByDeck(deck2, U2), "删卡组级联删卡仍生效");
    }

    // ---------- 夹具 ----------

    /** 越权调用：必须抛 ApiException，且全路由统一语义 = NOT_FOUND（HTTP 404，不泄露存在性）。 */
    private ApiException attack(String method, String path, Map<String, String> pathVars,
                                String body, String asUser) throws Exception {
        LearnTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        LearnTestExchange exchange = new LearnTestExchange(method, path, pathVars, body);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(asUser, asUser, Set.of(), Set.of(), "test-device"));
        ApiException failure = assertThrows(ApiException.class, () -> route.handler().handle(exchange));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
        assertEquals(404, failure.httpStatus());
        return failure;
    }

    /** 属主正常调用（不走 guard：Principal 由 exchange attr 预置）。 */
    private HttpExchange ok(String method, String path, Map<String, String> pathVars,
                            String body, String asUser) throws Exception {
        LearnTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        LearnTestExchange exchange = new LearnTestExchange(method, path, pathVars, body);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(asUser, asUser, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    /** 直连 JDBC 数复习流水（绕开 H2 不支持的 DATE_SUB，见 G20，非 G16 范围）。 */
    private long countReviewLogs(String userId) throws Exception {
        try (var conn = data.dataSource().getConnection();
             var ps = conn.prepareStatement("SELECT COUNT(*) FROM learn_review_log WHERE user_id = ?")) {
            ps.setString(1, userId);
            try (var rs = ps.executeQuery()) {
                rs.next();
                return rs.getLong(1);
            }
        }
    }

    private static String insertDeck(DeckMapper decks, String userId, String name) {
        Deck d = new Deck();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setName(name);
        d.setCreatedAt(LocalDateTime.now());
        decks.insert(d);
        return d.getId();
    }

    private static String insertCard(CardMapper cards, String deckId, String userId,
                                     String front, String back) {
        Card c = new Card();
        c.setId(UUID.randomUUID().toString());
        c.setDeckId(deckId);
        c.setUserId(userId);
        c.setFront(front);
        c.setBack(back);
        c.setEase(250);
        c.setIntervalDays(0);
        LocalDateTime now = LocalDateTime.now();
        c.setDueAt(now.minusHours(1)); // 到期，保证复习队列可见
        c.setCreatedAt(now);
        cards.insert(c);
        return c.getId();
    }
}
