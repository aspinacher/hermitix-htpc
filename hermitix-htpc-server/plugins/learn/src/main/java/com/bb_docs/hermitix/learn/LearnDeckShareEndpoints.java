package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.DeckShare;
import com.bb_docs.hermitix.learn.service.DeckShareService;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.fasterxml.jackson.databind.JsonNode;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * LRN-17 家庭共享卡组端点（G2 契约，业务逻辑在 DeckShareService）。
 *
 * <p>路由形态（键名 camelCase；宿主信封 {code,message,data} 由 json() 统一）：
 * · GET  /api/learn/shared/decks        → 我的可见卡组（属主+成员），[{id,name,createdAt,ownership}]
 * · GET  /api/learn/shared/decks/{id}   → 共享卡组详情（只读）：{id,name,createdAt,ownership,cards[]}
 * · GET  /api/learn/decks/{id}/share    → 成员列表（仅属主）：{deckId,items[],count}
 * · POST /api/learn/decks/{id}/share    → 添加/复活成员（仅属主）：body {userId[,role]} → {deckId,userId,role,status}
 * · DELETE /api/learn/decks/{id}/share?userId=x → 取消共享（仅属主）→ 204
 *
 * <p>路由顺序纪律：宿主 RouterImpl 为 first-match-wins——本类路由在 LearnPlugin 中先于
 * LearnEndpoints 的 /api/learn/decks/{id} 动态段族注册；顺序回归测试 = LearnRouteOrderTest。
 */
final class LearnDeckShareEndpoints {

    private LearnDeckShareEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        router.get("/api/learn/shared/decks", guard, e -> sharedDecks(e, c));
        router.get("/api/learn/shared/decks/{id}", guard, e -> sharedDeckDetail(e, c));
        router.get("/api/learn/decks/{id}/share", guard, e -> shareMembers(e, c));
        router.post("/api/learn/decks/{id}/share", guard, e -> shareDeck(e, c));
        router.delete("/api/learn/decks/{id}/share", guard, e -> unshareDeck(e, c));
    }

    /** 可见卡组列表：属主卡组（ownership=owner）+ active 成员卡组（ownership=shared）。 */
    private static void sharedDecks(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        List<Map<String, Object>> items = new ArrayList<>();
        for (DeckShareService.VisibleDeck visible : DeckShareService.visibleDecks(c.data(), userId)) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", visible.deck().getId());
            item.put("name", visible.deck().getName());
            item.put("createdAt", visible.deck().getCreatedAt() == null
                    ? null : visible.deck().getCreatedAt().toString());
            item.put("ownership", visible.owned() ? "owner" : "shared");
            items.add(item);
        }
        e.response().json(200, items);
    }

    /**
     * 共享卡组详情（只读）：属主视图卡片含调度字段；成员视图仅内容（front/back）——
     * 属主的复习进度（ease/intervalDays/dueAt）对成员不可见，共享不改复习归属。
     */
    private static void sharedDeckDetail(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String deckId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(deckId, "deck id");
        DeckShareService.Access access = DeckShareService.requireVisible(c.data(), userId, deckId);
        boolean owned = access.owned();
        List<Map<String, Object>> cards = new ArrayList<>();
        if (owned) {
            for (Card card : c.data().mapper(CardMapper.class).listByDeck(deckId, userId)) {
                cards.add(cardItem(card, true));
            }
        } else {
            for (Card card : c.data().mapper(CardMapper.class).listByDeckShared(deckId)) {
                cards.add(cardItem(card, false));
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", access.deck().getId());
        out.put("name", access.deck().getName());
        out.put("createdAt", access.deck().getCreatedAt() == null
                ? null : access.deck().getCreatedAt().toString());
        out.put("ownership", owned ? "owner" : "shared");
        out.put("cards", cards);
        e.response().json(200, out);
    }

    /** 成员列表（仅属主；DeckShareService.members 内做属主校验，非属主 404）。 */
    private static void shareMembers(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String deckId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(deckId, "deck id");
        List<DeckShare> members = DeckShareService.members(c.data(), userId, deckId);
        List<Map<String, Object>> items = new ArrayList<>();
        for (DeckShare member : members) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("userId", member.getUserId());
            item.put("role", member.getRole());
            item.put("status", member.getStatus());
            item.put("createdAt", member.getCreatedAt() == null
                    ? null : member.getCreatedAt().toString());
            items.add(item);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("deckId", deckId);
        out.put("items", items);
        out.put("count", items.size());
        e.response().json(200, out);
    }

    /** 共享（仅属主）：body {userId[,role]}；幂等（重复共享=复活/刷新）。 */
    private static void shareDeck(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String deckId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(deckId, "deck id");
        JsonNode node = LearnHttpSupport.jsonBody(e);
        String target = node.path("userId").asText(null);
        LearnHttpSupport.requireNonBlank(target, "userId");
        String role = node.path("role").asText(DeckShareService.ROLE_VIEWER);
        DeckShare share = DeckShareService.share(c.data(), userId, deckId, target, role);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("deckId", share.getDeckId());
        out.put("userId", share.getUserId());
        out.put("role", share.getRole());
        out.put("status", share.getStatus());
        e.response().json(200, out);
    }

    /** 取消共享（仅属主）：?userId= 目标成员；硬删=收回可见性。 */
    private static void unshareDeck(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String deckId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(deckId, "deck id");
        String target = e.request().queryParams().get("userId");
        LearnHttpSupport.requireNonBlank(target, "userId（查询参数）");
        DeckShareService.unshare(c.data(), userId, deckId, target);
        e.response().noContent();
    }

    /** 卡片项：属主视图含调度（ease/intervalDays/dueAt）；成员视图仅内容。 */
    private static Map<String, Object> cardItem(Card card, boolean withSchedule) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", card.getId());
        item.put("front", card.getFront());
        item.put("back", card.getBack());
        item.put("createdAt", card.getCreatedAt() == null ? null : card.getCreatedAt().toString());
        if (withSchedule) {
            item.put("ease", card.getEase());
            item.put("intervalDays", card.getIntervalDays());
            item.put("dueAt", card.getDueAt() == null ? null : card.getDueAt().toString());
        }
        return item;
    }
}
