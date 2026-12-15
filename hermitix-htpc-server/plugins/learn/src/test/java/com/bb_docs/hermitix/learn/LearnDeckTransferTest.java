package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.learn.service.DeckTransfer;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Passwords;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.time.temporal.ChronoUnit;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** LRN-16 卡组导入导出单测（SC-L08）：导出隐私口径 / 往返一致率 100% / 导入校验正反集 / 重名后缀 / 原子性。 */
class LearnDeckTransferTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final ObjectMapper JSON = new ObjectMapper();

    private LearnH2DataAccess data;
    private LearnTestRouter router;
    private String deck1;

    @BeforeEach
    void setUp() {
        SpaceUnlockRegistry.clear();
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        router = new LearnTestRouter();
        LearnEndpoints.Ctx ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        LearnDeckTransferEndpoints.register(router, ctx);

        DeckMapper decks = data.mapper(DeckMapper.class);
        CardMapper cards = data.mapper(CardMapper.class);
        deck1 = insertDeck(decks, U1, "英语单词");
        insertCard(cards, deck1, U1, "apple", "苹果", 250, 0,
                LocalDateTime.now().minusHours(1).truncatedTo(ChronoUnit.SECONDS));
        insertCard(cards, deck1, U1, "banana", "香蕉", 280, 3,
                LocalDateTime.parse("2026-12-31T08:00:00"));
    }

    @AfterEach
    void tearDown() {
        SpaceUnlockRegistry.clear();
        if (data != null) {
            data.close();
        }
    }

    // ---------- 导出 ----------

    @Test
    @DisplayName("LRN-16 导出正路：格式/版本/卡组名/卡片内容正确，且不含任何 id/userId/口令字段")
    @SuppressWarnings("unchecked")
    void exportHappyPathAndPrivacyFields() throws Exception {
        HttpExchange e = call("GET", "/api/learn/decks/{id}/export", null, Map.of("id", deck1), null, U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e.response()).status());
        Map<String, Object> payload = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) e.response()).body();
        assertEquals(DeckTransfer.FORMAT, payload.get("format"));
        assertEquals(DeckTransfer.FORMAT_VERSION, payload.get("formatVersion"));
        assertNotNull(payload.get("exportedAt"));
        Map<String, Object> deck = (Map<String, Object>) payload.get("deck");
        assertEquals(Set.of("name"), deck.keySet(), "卡组元数据只允许 name（无 id/userId/存储绑定）");
        assertEquals("英语单词", deck.get("name"));
        List<Map<String, Object>> cards = (List<Map<String, Object>>) payload.get("cards");
        assertEquals(2, cards.size());
        Map<String, Object> first = cards.stream().filter(c -> "apple".equals(c.get("front"))).findFirst().orElseThrow();
        assertEquals(Set.of("front", "back", "ease", "intervalDays", "dueAt"), first.keySet());
        assertEquals("苹果", first.get("back"));
        assertEquals(250, first.get("ease"));
        Map<String, Object> second = cards.stream().filter(c -> "banana".equals(c.get("front"))).findFirst().orElseThrow();
        assertEquals(280, second.get("ease"));
        assertEquals(3, second.get("intervalDays"));
        assertEquals(LocalDateTime.parse("2026-12-31T08:00:00"),
                LocalDateTime.parse(String.valueOf(second.get("dueAt"))),
                "dueAt 导出为可回环解析的 ISO-8601 本地时间（秒为 0 时 toString 省略尾段，parse 兼容）");
        assertNoPrivacyKeys(payload);
    }

    @Test
    @DisplayName("LRN-16 导出越权：非属主导出 → 404（G16 口径不泄露存在性）")
    void exportNonOwnerGets404() throws Exception {
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/decks/{id}/export", null,
                Map.of("id", deck1), null, U2);
    }

    @Test
    @DisplayName("LRN-16 导出不存在卡组 → 404")
    void exportMissingDeckGets404() throws Exception {
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/decks/{id}/export", null,
                Map.of("id", "no-such-deck"), null, U1);
    }

    @Test
    @DisplayName("LRN-16 密码锁卡组导出：无令牌 423；持 X-Space-Unlock 有效令牌 200（与 listCards 同口径）")
    void exportLockedDeckRequiresUnlockToken() throws Exception {
        data.mapper(DeckMapper.class).setPassword(deck1, Passwords.hash("secret-123"));
        expectFailure(ErrorCode.LOCKED, "GET", "/api/learn/decks/{id}/export", null,
                Map.of("id", deck1), null, U1);
        String token = SpaceUnlockRegistry.issue("learn:deck:" + deck1);
        LearnTestExchange exchange = new LearnTestExchange("GET", "/api/learn/decks/{id}/export",
                Map.of("id", deck1), null);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(U1, U1, Set.of(), Set.of(), "test-device"));
        LearnTestExchange unlocked = exchange.withHeader("X-Space-Unlock", token);
        LearnTestRouter.Route route = router.route("GET", "/api/learn/decks/{id}/export");
        assertNotNull(route);
        route.handler().handle(unlocked);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) unlocked.response()).status());
    }

    // ---------- 导入 ----------

    @Test
    @DisplayName("LRN-16 导入正路：新卡组属主=导入者，卡片调度按载荷、缺省回退初值")
    void importHappyPath() throws Exception {
        String payload = importPayload("数学卡片",
                "{\"front\":\"f1\",\"back\":\"b1\"}",
                "{\"front\":\"f2\",\"back\":\"b2\",\"ease\":300,\"intervalDays\":7,\"dueAt\":\"2027-01-02T09:30:00\"}");
        HttpExchange e = call("POST", "/api/learn/decks/import", null, Map.of(), payload, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e.response()).status());
        Map<?, ?> out = (Map<?, ?>) ((LearnTestExchange.CapturedResponse) e.response()).body();
        assertEquals("数学卡片", out.get("name"));
        assertEquals(2, out.get("cardCount"));
        String newDeckId = (String) out.get("id");
        Deck created = data.mapper(DeckMapper.class).findByOwner(newDeckId, U2);
        assertNotNull(created, "新卡组必须归导入者所有");
        assertEquals("数学卡片", created.getName());
        List<Card> cards = data.mapper(CardMapper.class).listByDeck(newDeckId, U2);
        assertEquals(2, cards.size());
        Card minimal = cards.stream().filter(c -> "f1".equals(c.getFront())).findFirst().orElseThrow();
        assertEquals(U2, minimal.getUserId(), "卡片复习归属=导入者（导出不改复习归属）");
        assertEquals(250, minimal.getEase(), "缺省 ease 回退初值");
        assertEquals(0, minimal.getIntervalDays());
        assertNotNull(minimal.getDueAt(), "缺省 dueAt 回退当前时间（截断整秒）");
        assertEquals(0, minimal.getDueAt().getNano(), "缺省 dueAt 必须截断到整秒");
        Card scheduled = cards.stream().filter(c -> "f2".equals(c.getFront())).findFirst().orElseThrow();
        assertEquals(300, scheduled.getEase());
        assertEquals(7, scheduled.getIntervalDays());
        assertEquals(LocalDateTime.parse("2027-01-02T09:30:00"), scheduled.getDueAt());
    }

    @Test
    @DisplayName("LRN-16 往返一致率 100%：导出→导入→再导出，卡组名与卡片内容/调度逐项一致")
    @SuppressWarnings("unchecked")
    void exportImportRoundTripIsLossless() throws Exception {
        HttpExchange first = call("GET", "/api/learn/decks/{id}/export", null, Map.of("id", deck1), null, U1);
        Map<String, Object> payload = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) first.response()).body();
        String reimportJson = JSON.writeValueAsString(payload);
        HttpExchange imported = call("POST", "/api/learn/decks/import", null, Map.of(), reimportJson, U2);
        Map<?, ?> out = (Map<?, ?>) ((LearnTestExchange.CapturedResponse) imported.response()).body();
        assertEquals("英语单词", out.get("name"), "导入者无同名卡组时保持原名");
        HttpExchange second = call("GET", "/api/learn/decks/{id}/export", null,
                Map.of("id", (String) out.get("id")), null, U2);
        Map<String, Object> again = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) second.response()).body();
        assertEquals(payload.get("deck"), again.get("deck"));
        List<Map<String, Object>> before = sortedCards((List<Map<String, Object>>) payload.get("cards"));
        List<Map<String, Object>> after = sortedCards((List<Map<String, Object>>) again.get("cards"));
        assertEquals(before, after, "导出→导入→导出 内容一致率必须 100%");
    }

    @Test
    @DisplayName("LRN-16 重名自动加后缀：同名存在 → 名 (2)、再重 → 名 (3)")
    void importNameCollisionGetsSuffix() throws Exception {
        String payload = importPayload("英语单词", "{\"front\":\"f\",\"back\":\"b\"}");
        HttpExchange first = call("POST", "/api/learn/decks/import", null, Map.of(), payload, U1);
        assertEquals("英语单词 (2)", ((Map<?, ?>) ((LearnTestExchange.CapturedResponse) first.response()).body()).get("name"));
        HttpExchange second = call("POST", "/api/learn/decks/import", null, Map.of(), payload, U1);
        assertEquals("英语单词 (3)", ((Map<?, ?>) ((LearnTestExchange.CapturedResponse) second.response()).body()).get("name"));
    }

    @Test
    @DisplayName("LRN-16 重名候选耗尽 → 409 CONFLICT")
    void importNameExhaustionGets409() throws Exception {
        DeckMapper decks = data.mapper(DeckMapper.class);
        insertDeck(decks, U1, "冲突名");
        for (int n = 2; n <= DeckTransfer.MAX_NAME_ATTEMPTS + 1; n++) {
            insertDeck(decks, U1, "冲突名 (" + n + ")");
        }
        String payload = importPayload("冲突名", "{\"front\":\"f\",\"back\":\"b\"}");
        expectFailure(ErrorCode.CONFLICT, "POST", "/api/learn/decks/import", null, Map.of(), payload, U1);
    }

    // ---------- 导入校验反例（全部 400 且零写入） ----------

    @Test
    @DisplayName("LRN-16 非法 JSON / 空请求体 / 非对象载荷 → 400")
    void importMalformedPayloadGets400() throws Exception {
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null,
                Map.of(), "{not valid json", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(), null, U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null,
                Map.of(), "[1,2,3]", U2);
    }

    @Test
    @DisplayName("LRN-16 format/版本校验：错 format、错版本、缺版本 → 400")
    void importFormatAndVersionChecks() throws Exception {
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                "{\"format\":\"other\",\"formatVersion\":1,\"deck\":{\"name\":\"n\"},\"cards\":[]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                "{\"format\":\"hermitix-learn-deck\",\"formatVersion\":2,\"deck\":{\"name\":\"n\"},\"cards\":[]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                "{\"format\":\"hermitix-learn-deck\",\"deck\":{\"name\":\"n\"},\"cards\":[]}", U2);
    }

    @Test
    @DisplayName("LRN-16 字段校验反例：缺名/空面/超长 front/back/非法 ease/非法 dueAt/cards 非数组 → 400 且零写入")
    void importFieldValidationGets400() throws Exception {
        String base = "{\"format\":\"hermitix-learn-deck\",\"formatVersion\":1,";
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                base + "\"deck\":{},\"cards\":[]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                base + "\"deck\":{\"name\":\"n\"},\"cards\":[{\"front\":\"\",\"back\":\"b\"}]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                base + "\"deck\":{\"name\":\"n\"},\"cards\":[{\"front\":\"" + "x".repeat(1001) + "\",\"back\":\"b\"}]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                base + "\"deck\":{\"name\":\"n\"},\"cards\":[{\"front\":\"f\",\"back\":\"" + "y".repeat(2001) + "\"}]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                base + "\"deck\":{\"name\":\"n\"},\"cards\":[{\"front\":\"f\",\"back\":\"b\",\"ease\":129}]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                base + "\"deck\":{\"name\":\"n\"},\"cards\":[{\"front\":\"f\",\"back\":\"b\",\"dueAt\":\"not-a-date\"}]}", U2);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(),
                base + "\"deck\":{\"name\":\"n\"},\"cards\":{}}", U2);
        assertTrue(data.mapper(DeckMapper.class).listByUser(U2).isEmpty(), "校验失败必须零写入");
    }

    @Test
    @DisplayName("LRN-16 卡片数超上限（2001）→ 400")
    void importTooManyCardsGets400() throws Exception {
        StringBuilder cards = new StringBuilder();
        for (int i = 0; i <= DeckTransfer.MAX_IMPORT_CARDS; i++) {
            if (i > 0) {
                cards.append(',');
            }
            cards.append("{\"front\":\"f\",\"back\":\"b\"}");
        }
        String payload = "{\"format\":\"hermitix-learn-deck\",\"formatVersion\":1,\"deck\":{\"name\":\"n\"},\"cards\":["
                + cards + "]}";
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(), payload, U2);
    }

    @Test
    @DisplayName("LRN-16 导入原子性：第 3 张卡非法 → 400 且卡组与卡片零写入")
    void importIsAtomicOnInvalidCard() throws Exception {
        String payload = importPayload("原子性",
                "{\"front\":\"f1\",\"back\":\"b1\"}",
                "{\"front\":\"f2\",\"back\":\"b2\"}",
                "{\"front\":\"\",\"back\":\"b3\"}");
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/import", null, Map.of(), payload, U2);
        assertTrue(data.mapper(DeckMapper.class).listByUser(U2).isEmpty(), "非法导入不得留下卡组");
        assertEquals(0, countCards(U2), "非法导入不得留下卡片");
    }

    @Test
    @DisplayName("LRN-16 向前兼容：未知字段忽略；空卡组导入成功")
    void importIgnoresUnknownFieldsAndAllowsEmptyDeck() throws Exception {
        String payload = "{\"format\":\"hermitix-learn-deck\",\"formatVersion\":1,\"extraTop\":true,\"deck\":{\"name\":\"空卡组\",\"futureField\":1},\"cards\":[]}";
        HttpExchange e = call("POST", "/api/learn/decks/import", null, Map.of(), payload, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e.response()).status());
        Map<?, ?> out = (Map<?, ?>) ((LearnTestExchange.CapturedResponse) e.response()).body();
        assertEquals(0, out.get("cardCount"));
        assertEquals(0, data.mapper(CardMapper.class).countByDeck((String) out.get("id"), U2));
        String withCardExtras = "{\"format\":\"hermitix-learn-deck\",\"formatVersion\":1,\"deck\":{\"name\":\"带未知字段\"},\"cards\":[{\"front\":\"f\",\"back\":\"b\",\"note\":\"x\"}]}";
        HttpExchange e2 = call("POST", "/api/learn/decks/import", null, Map.of(), withCardExtras, U2);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) e2.response()).status());
    }

    // ---------- 夹具 ----------

    private HttpExchange call(String method, String template, String query, Map<String, String> pathVars,
                              String body, String asUser) throws Exception {
        LearnTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        LearnTestExchange exchange = new LearnTestExchange(method, template, query, pathVars, body);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(asUser, asUser, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private void expectFailure(ErrorCode code, String method, String template, String query,
                              Map<String, String> pathVars, String body, String asUser) throws Exception {
        LearnTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        LearnTestExchange exchange = new LearnTestExchange(method, template, query, pathVars, body);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(asUser, asUser, Set.of(), Set.of(), "test-device"));
        ApiException failure = assertThrows(ApiException.class, () -> route.handler().handle(exchange));
        assertEquals(code, failure.code());
        assertEquals(code.status(), failure.httpStatus());
    }

    /** 载荷递归断言：不得出现任何 id/userId/口令/复习流水字段（LRN-16 隐私验收）。 */
    private static void assertNoPrivacyKeys(Object node) {
        Set<String> forbidden = Set.of("id", "deckId", "cardId", "userId", "ownerId",
                "passwordHash", "password", "reviewLogs", "storageProfileId", "storagePrefix");
        if (node instanceof Map<?, ?> map) {
            for (Map.Entry<?, ?> entry : map.entrySet()) {
                String key = String.valueOf(entry.getKey());
                assertFalse(forbidden.contains(key), "导出载荷不得含隐私/标识字段: " + key);
                assertNoPrivacyKeys(entry.getValue());
            }
        } else if (node instanceof List<?> list) {
            for (Object item : list) {
                assertNoPrivacyKeys(item);
            }
        }
    }

    private static List<Map<String, Object>> sortedCards(List<Map<String, Object>> cards) {
        return cards.stream()
                .sorted(Comparator.comparing(c -> String.valueOf(c.get("front"))))
                .toList();
    }

    private static String importPayload(String name, String... cardJsonObjects) {
        return "{\"format\":\"hermitix-learn-deck\",\"formatVersion\":1,\"deck\":{\"name\":\"" + name + "\"},\"cards\":["
                + String.join(",", cardJsonObjects) + "]}";
    }

    private long countCards(String userId) throws Exception {
        try (var conn = data.dataSource().getConnection();
             var ps = conn.prepareStatement("SELECT COUNT(*) FROM learn_card WHERE user_id = ?")) {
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

    private static String insertCard(CardMapper cards, String deckId, String userId, String front, String back,
                                     int ease, int intervalDays, LocalDateTime dueAt) {
        Card c = new Card();
        c.setId(UUID.randomUUID().toString());
        c.setDeckId(deckId);
        c.setUserId(userId);
        c.setFront(front);
        c.setBack(back);
        c.setEase(ease);
        c.setIntervalDays(intervalDays);
        c.setDueAt(dueAt);
        c.setCreatedAt(LocalDateTime.now());
        cards.insert(c);
        return c.getId();
    }
}
