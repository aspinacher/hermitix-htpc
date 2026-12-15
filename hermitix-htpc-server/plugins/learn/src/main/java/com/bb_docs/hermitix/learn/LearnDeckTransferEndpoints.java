package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.learn.service.DeckTransfer;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry;
import com.fasterxml.jackson.databind.JsonNode;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * LRN-16 卡组导入导出端点（SC-L08 文本备份；格式与校验口径在 DeckTransfer）。
 *
 * <p>路由形态：
 * · GET  /api/learn/decks/{id}/export → JSON 导出（仅属主；密码锁卡组须 X-Space-Unlock 令牌，
 *   与 listCards 同口径，否则 423）→ {format,formatVersion,exportedAt,deck,cards}
 * · POST /api/learn/decks/import     ← JSON 载荷 → 创建新卡组 {id,name,cardCount}；
 *   重名自动加后缀（"名 (2)"起），候选耗尽 409；校验失败一律 400 且零写入。
 *
 * <p>路由顺序纪律：宿主 first-match-wins——本类路由先于 LearnEndpoints 的动态段族注册
 * （LearnPlugin 装配顺序；回归测试 = LearnRouteOrderTest）。
 */
final class LearnDeckTransferEndpoints {

    private LearnDeckTransferEndpoints() {
    }

    static void register(Router router, LearnEndpoints.Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());
        router.get("/api/learn/decks/{id}/export", guard, e -> exportDeck(e, c));
        router.post("/api/learn/decks/import", guard, e -> importDeck(e, c));
    }

    /** 导出：仅属主（非属主 404 不泄露存在性）；载荷不含任何 id/userId/口令/复习流水。 */
    private static void exportDeck(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String deckId = e.request().pathVar("id");
        LearnHttpSupport.requireNonBlank(deckId, "deck id");
        Deck deck = c.data().mapper(DeckMapper.class).findByOwner(deckId, userId);
        if (deck == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "卡组不存在: " + deckId);
        }
        // 密码锁卡组与 listCards 同口径：内容导出须持有效解锁令牌（SpaceUnlockRegistry，键 learn:deck:<id>）
        if (deck.isPasswordEnabled()) {
            String token = e.request().header("X-Space-Unlock");
            if (!SpaceUnlockRegistry.valid("learn:deck:" + deckId, token)) {
                throw new ApiException(ErrorCode.LOCKED, "卡组已加锁，请先解锁");
            }
        }
        List<Card> cards = c.data().mapper(CardMapper.class).listByDeck(deckId, userId);
        e.response().json(200, DeckTransfer.buildExport(deck, cards));
    }

    /** 导入：全量校验通过才落库（校验失败零写入）；新卡组属主=导入者，复习归属天然隔离。 */
    private static void importDeck(HttpExchange e, LearnEndpoints.Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        JsonNode root = LearnHttpSupport.jsonBody(e);
        DeckTransfer.ImportPlan plan = DeckTransfer.parseImport(root);
        Deck deck = DeckTransfer.applyImport(c.data(), userId, plan);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", deck.getId());
        out.put("name", deck.getName());
        out.put("cardCount", plan.cards().size());
        e.response().json(200, out);
    }
}
