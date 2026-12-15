package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.mapper.DeckShareMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.learn.model.DeckShare;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Passwords;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.SQLException;
import java.time.LocalDateTime;
import java.time.temporal.ChronoUnit;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** LRN-17 家庭共享卡组单测（G2 契约）：共享/取消/成员列表正反对 + 非成员零可见 + 复习归属隔离 + 迁移 H2 实证。 */
class LearnDeckShareTest {

    private static final String U1 = "u1";
    private static final String U2 = "u2";
    private static final String U3 = "u3";

    private LearnH2DataAccess data;
    private LearnTestRouter router;
    private org.flywaydb.core.api.output.MigrateResult migration;
    private String deck1;
    private String deck2;
    private String card1;
    private String card2;
    private String cardU2;

    @BeforeEach
    void setUp() {
        SpaceUnlockRegistry.clear();
        data = LearnH2DataAccess.start();
        migration = data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        router = new LearnTestRouter();
        LearnEndpoints.Ctx ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        // 生产注册顺序（LearnPlugin.start 一致）：新路由先、LearnEndpoints 后
        LearnDeckShareEndpoints.register(router, ctx);
        LearnDeckTransferEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);

        DeckMapper decks = data.mapper(DeckMapper.class);
        CardMapper cards = data.mapper(CardMapper.class);
        deck1 = insertDeck(decks, U1, "英语单词");
        card1 = insertCard(cards, deck1, U1, "apple", "苹果");
        card2 = insertCard(cards, deck1, U1, "banana", "香蕉");
        deck2 = insertDeck(decks, U2, "日语单词");
        cardU2 = insertCard(cards, deck2, U2, "tomato", "番茄");
    }

    @AfterEach
    void tearDown() {
        SpaceUnlockRegistry.clear();
        if (data != null) {
            data.close();
        }
    }

    // ---------- 迁移 H2 实证 ----------

    @Test
    @DisplayName("迁移 H2 实证：V4 success=true + learn_deck_share 表结构 8 列 + uk(deck_id,user_id) 拒重")
    void migrationV4AppliedOnH2() throws Exception {
        assertTrue(migration.success, "Flyway 迁移必须成功");
        try (var conn = data.dataSource().getConnection();
             var st = conn.createStatement()) {
            try (var rs = st.executeQuery(
                    "SELECT COUNT(*) FROM information_schema.tables WHERE UPPER(table_name) = 'LEARN_DECK_SHARE'")) {
                rs.next();
                assertEquals(1, rs.getInt(1), "learn_deck_share 表必须存在");
            }
            try (var rs = st.executeQuery(
                    "SELECT COUNT(*) FROM information_schema.columns WHERE UPPER(table_name) = 'LEARN_DECK_SHARE'")) {
                rs.next();
                assertEquals(8, rs.getInt(1), "表结构必须为 8 列");
            }
            try (var rs = st.executeQuery(
                    "SELECT \"success\" FROM \"flyway_schema_history_learn_test\" WHERE \"version\" = '4'")) {
                assertTrue(rs.next(), "history 必须有 V4 行");
                assertTrue(rs.getBoolean(1), "V4 history success 必须为 true");
            }
            // uk 实证：同 (deck_id,user_id) 第二行必须被拒（直连 JDBC 绕过 upsert）
            st.execute("INSERT INTO learn_deck_share (id, deck_id, owner_id, user_id, role, status, created_at, updated_at) "
                    + "VALUES ('t1', 'd-t', 'u1', 'u2', 'viewer', 'active', NULL, NULL)");
            assertThrows(SQLException.class, () -> st.execute(
                    "INSERT INTO learn_deck_share (id, deck_id, owner_id, user_id, role, status, created_at, updated_at) "
                            + "VALUES ('t2', 'd-t', 'u1', 'u2', 'viewer', 'active', NULL, NULL)"),
                    "uk_learn_deck_share 必须拒绝重复 (deck_id,user_id)");
            st.execute("DELETE FROM learn_deck_share WHERE deck_id = 'd-t'");
        }
    }

    // ---------- 共享正路与成员可见 ----------

    @Test
    @DisplayName("共享正路：u1→u2 共享后，u2 可见列表含共享组（owner/shared 标志），详情只读内容、无属主调度")
    @SuppressWarnings("unchecked")
    void shareHappyPathAndMemberVisibility() throws Exception {
        HttpExchange shared = call("POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), "{\"userId\":\"" + U2 + "\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) shared.response()).status());
        Map<?, ?> out = (Map<?, ?>) ((LearnTestExchange.CapturedResponse) shared.response()).body();
        assertEquals(deck1, out.get("deckId"));
        assertEquals(U2, out.get("userId"));
        assertEquals("viewer", out.get("role"));
        assertEquals("active", out.get("status"));

        // u2 可见列表：共享组 + 自有组
        HttpExchange list = call("GET", "/api/learn/shared/decks", null, Map.of(), null, U2);
        List<Map<String, Object>> items = (List<Map<String, Object>>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        assertEquals(2, items.size());
        Map<String, Object> sharedItem = items.stream().filter(i -> deck1.equals(i.get("id"))).findFirst().orElseThrow();
        assertEquals("shared", sharedItem.get("ownership"));
        assertEquals("英语单词", sharedItem.get("name"));
        Map<String, Object> ownItem = items.stream().filter(i -> deck2.equals(i.get("id"))).findFirst().orElseThrow();
        assertEquals("owner", ownItem.get("ownership"));

        // u2 读共享卡组详情：卡片内容可见，但无属主调度字段（ease/intervalDays/dueAt）
        HttpExchange detail = call("GET", "/api/learn/shared/decks/{id}", null,
                Map.of("id", deck1), null, U2);
        Map<String, Object> detailBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) detail.response()).body();
        assertEquals("shared", detailBody.get("ownership"));
        assertEquals("英语单词", detailBody.get("name"));
        List<Map<String, Object>> cards = (List<Map<String, Object>>) detailBody.get("cards");
        assertEquals(2, cards.size());
        for (Map<String, Object> card : cards) {
            assertEquals(Set.of("id", "front", "back", "createdAt"), card.keySet(),
                    "成员视图只给内容字段，属主复习进度不可见");
        }

        // u1（属主）经同一端点：ownership=owner，卡片含调度字段
        HttpExchange ownerDetail = call("GET", "/api/learn/shared/decks/{id}", null,
                Map.of("id", deck1), null, U1);
        Map<String, Object> ownerBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) ownerDetail.response()).body();
        assertEquals("owner", ownerBody.get("ownership"));
        List<Map<String, Object>> ownerCards = (List<Map<String, Object>>) ownerBody.get("cards");
        assertTrue(ownerCards.get(0).containsKey("ease"), "属主视图含调度字段");
        assertTrue(ownerCards.get(0).containsKey("dueAt"));
    }

    @Test
    @DisplayName("共享幂等：重复共享 200 且成员仅一行；成员列表仅属主可见")
    @SuppressWarnings("unchecked")
    void shareIsIdempotentAndMembersOwnerOnly() throws Exception {
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        HttpExchange again = call("POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), "{\"userId\":\"" + U2 + "\"}", U1);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) again.response()).status());

        HttpExchange members = call("GET", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), null, U1);
        Map<String, Object> membersBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) members.response()).body();
        assertEquals(1, membersBody.get("count"));
        List<Map<String, Object>> items = (List<Map<String, Object>>) membersBody.get("items");
        assertEquals(U2, items.get(0).get("userId"));
        assertEquals("viewer", items.get(0).get("role"));
        assertEquals("active", items.get(0).get("status"));

        // 非属主读成员列表 → 404
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), null, U2);
    }

    // ---------- 取消共享 ----------

    @Test
    @DisplayName("取消共享：204 收回可见性（列表/详情均 404）；重新共享恢复")
    void unshareRevokesVisibility() throws Exception {
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        HttpExchange removed = call("DELETE", "/api/learn/decks/{id}/share", "userId=" + U2,
                Map.of("id", deck1), null, U1);
        assertTrue(((LearnTestExchange.CapturedResponse) removed.response()).isNoContent());

        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/shared/decks/{id}", null,
                Map.of("id", deck1), null, U2);
        assertTrue(data.mapper(DeckShareMapper.class).listByDeck(deck1).isEmpty());

        // 重新共享 → 恢复可见
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        HttpExchange list = call("GET", "/api/learn/shared/decks", null, Map.of(), null, U2);
        List<?> items = (List<?>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        assertEquals(2, items.size());
    }

    @Test
    @DisplayName("取消共享反例：非成员 → 404；缺 userId 参数 → 400；非属主操作 → 404")
    void unshareFailureModes() throws Exception {
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/decks/{id}/share", "userId=" + U3,
                Map.of("id", deck1), null, U1);
        expectFailure(ErrorCode.BAD_REQUEST, "DELETE", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), null, U1);
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/decks/{id}/share", "userId=" + U2,
                Map.of("id", deck1), null, U2);
        assertEquals(1, data.mapper(DeckShareMapper.class).listByDeck(deck1).size(), "越权取消不得生效");
    }

    // ---------- 权限边界 ----------

    @Test
    @DisplayName("非成员零可见：他人卡组对 u3 列表/详情/管理全 404（G16 口径）")
    void nonMemberZeroVisibility() throws Exception {
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/shared/decks/{id}", null,
                Map.of("id", deck1), null, U3);
        HttpExchange list = call("GET", "/api/learn/shared/decks", null, Map.of(), null, U3);
        assertTrue(((List<?>) ((LearnTestExchange.CapturedResponse) list.response()).body()).isEmpty(),
                "u3 无自有卡组且非成员 → 可见列表为空");
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), "{\"userId\":\"" + U3 + "\"}", U3);
        expectFailure(ErrorCode.NOT_FOUND, "GET", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), null, U3);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/decks/{id}/share", "userId=" + U2,
                Map.of("id", deck1), null, U3);
    }

    @Test
    @DisplayName("共享写权限不放大：成员对共享卡组建卡/改卡/删卡/评级仍 404（G16 保持）")
    void memberHasNoWriteAccess() throws Exception {
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/decks/{id}/cards", null,
                Map.of("id", deck1), "{\"front\":\"f\",\"back\":\"b\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "PUT", "/api/learn/cards/{id}", null,
                Map.of("id", card1), "{\"front\":\"x\",\"back\":\"y\"}", U2);
        expectFailure(ErrorCode.NOT_FOUND, "DELETE", "/api/learn/decks/{id}", null,
                Map.of("id", deck1), null, U2);
        assertEquals(2, data.mapper(CardMapper.class).countByDeck(deck1, U1), "共享不得放大写权限");
    }

    @Test
    @DisplayName("复习归属隔离：共享卡组不进成员复习队列；成员评级他人卡 → 404 且零流水")
    @SuppressWarnings("unchecked")
    void reviewAttributionStaysPerUser() throws Exception {
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        HttpExchange queue = call("GET", "/api/learn/review", null, Map.of(), null, U2);
        Map<String, Object> queueBody = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) queue.response()).body();
        assertEquals(1, queueBody.get("count"), "u2 队列只含自有到期卡");
        List<Card> items = (List<Card>) queueBody.get("items");
        assertEquals(1, items.size());
        assertEquals(cardU2, items.get(0).getId());

        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/review/{cardId}", null,
                Map.of("cardId", card1), "{\"grade\":2}", U2);
        assertEquals(0, countReviewLogs(U2), "越权/共享评级不得写流水");
        assertNotNull(data.mapper(CardMapper.class).findById(card1, U1), "卡片仍在属主名下");
    }

    @Test
    @DisplayName("共享语义限制：共享自己 → 422；role 非 viewer → 422；密码锁卡组 → 422；缺 userId → 400；卡组不存在 → 404")
    void shareSemanticLimits() throws Exception {
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), "{\"userId\":\"" + U1 + "\"}", U1);
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), "{\"userId\":\"" + U2 + "\",\"role\":\"editor\"}", U1);
        expectFailure(ErrorCode.BAD_REQUEST, "POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck1), "{}", U1);
        expectFailure(ErrorCode.NOT_FOUND, "POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", "no-such"), "{\"userId\":\"" + U2 + "\"}", U1);
        // 密码锁卡组禁止共享（锁语义优先）
        data.mapper(DeckMapper.class).setPassword(deck2, Passwords.hash("secret-123"));
        expectFailure(ErrorCode.VALIDATION, "POST", "/api/learn/decks/{id}/share", null,
                Map.of("id", deck2), "{\"userId\":\"" + U1 + "\"}", U2);
    }

    @Test
    @DisplayName("属主删卡组级联删除共享行；成员可见列表不再含该组")
    @SuppressWarnings("unchecked")
    void ownerDeleteCascadesShares() throws Exception {
        call("POST", "/api/learn/decks/{id}/share", null, Map.of("id", deck1),
                "{\"userId\":\"" + U2 + "\"}", U1);
        HttpExchange deleted = call("DELETE", "/api/learn/decks/{id}", null,
                Map.of("id", deck1), null, U1);
        assertTrue(((LearnTestExchange.CapturedResponse) deleted.response()).isNoContent());
        assertTrue(data.mapper(DeckShareMapper.class).listByDeck(deck1).isEmpty(), "共享行必须级联删除");
        assertNull(data.mapper(DeckMapper.class).findByOwner(deck1, U1));

        HttpExchange list = call("GET", "/api/learn/shared/decks", null, Map.of(), null, U2);
        List<Map<String, Object>> items = (List<Map<String, Object>>) ((LearnTestExchange.CapturedResponse) list.response()).body();
        assertTrue(items.stream().noneMatch(i -> deck1.equals(i.get("id"))),
                "已删卡组不得出现在成员可见列表");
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

    private static String insertCard(CardMapper cards, String deckId, String userId, String front, String back) {
        Card c = new Card();
        c.setId(UUID.randomUUID().toString());
        c.setDeckId(deckId);
        c.setUserId(userId);
        c.setFront(front);
        c.setBack(back);
        c.setEase(250);
        c.setIntervalDays(0);
        c.setDueAt(LocalDateTime.now().minusHours(1).truncatedTo(ChronoUnit.SECONDS));
        c.setCreatedAt(LocalDateTime.now());
        cards.insert(c);
        return c.getId();
    }
}
