package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.mapper.ReviewLogMapper;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.learn.model.ReviewLog;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.learn.service.Sm2;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.time.temporal.ChronoUnit;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/** learn 端点装配（M4，docs/05 LE-1~3）：宿主统一信封（json() 只写 data）。
 *
 * <p>G16 修复（SEV-1 越权）：11 条路由在按 id 访问资源前一律先做属主校验；
 * mapper 查询/写全部按 userId 过滤（禁止「查出再判断」）；嵌套访问（卡片经卡组）
 * 先校验卡组归属。越权语义全路由统一：非属主资源等价于「不存在」→ 404 NOT_FOUND，
 * 不泄露资源存在性（FORBIDDEN 会告诉攻击者 id 有效，故不采用）。
 */
final class LearnEndpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    record Ctx(DataAccess data, AuthService auth,
               com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles,
               com.bb_docs.hermitix.server.api.spi.ParentalGovernance parental) {

        /** 三参兼容构造（既有测试夹具/装配）：parental=null → LRN-20 过滤 fail-open（分册1 §6 防御降级）。 */
        Ctx(DataAccess data, AuthService auth,
            com.bb_docs.hermitix.server.api.spi.StorageProfiles storageProfiles) {
            this(data, auth, storageProfiles, null);
        }
    }

    private LearnEndpoints() {
    }

    static void register(Router router, Ctx c) {
        Middleware guard = LearnGuard.guard(c.auth());

        // LE-1 卡组 CRUD
        router.get("/api/learn/decks", guard, e -> decks(e, c));
        router.post("/api/learn/decks", guard, e -> createDeck(e, c));
        router.put("/api/learn/decks/{id}", guard, e -> renameDeck(e, c));
        router.delete("/api/learn/decks/{id}", guard, e -> deleteDeck(e, c));
        router.get("/api/learn/decks/{id}/cards", guard, e -> listCards(e, c));

        // 第240轮·§3 空间密码（学习卡组）
        router.put("/api/learn/decks/{id}/password", guard, e -> setDeckPassword(e, c));
        router.delete("/api/learn/decks/{id}/password", guard, e -> clearDeckPassword(e, c));
        router.get("/api/learn/decks/{id}/password", guard, e -> deckPasswordState(e, c));
        router.post("/api/learn/decks/{id}/unlock", guard, e -> unlockDeck(e, c));
        router.post("/api/learn/decks/{id}/cards", guard, e -> createCard(e, c));
        router.put("/api/learn/cards/{id}", guard, e -> updateCard(e, c));
        router.delete("/api/learn/cards/{id}", guard, e -> deleteCard(e, c));

        // LE-2 复习队列 + 评级
        router.get("/api/learn/review", guard, e -> reviewQueue(e, c));
        router.post("/api/learn/review/{cardId}", guard, e -> grade(e, c));

        // LE-3 统计
        router.get("/api/learn/stats", guard, e -> stats(e, c));
    }

    // ---------- LE-1 卡组/卡片 CRUD ----------

    private static void decks(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        e.response().json(200, c.data().mapper(DeckMapper.class).listByUser(userId));
    }

    private static void createDeck(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String name = jsonBody(e).path("name").asText(null);
        requireNonBlank(name, "name");
        // 第234轮·批H：卡组可选绑定对象存储与路径（空=域默认 + deck/<id>/）
        String profileId = jsonBody(e).path("storageProfileId").asText(null);
        String prefix = jsonBody(e).path("storagePrefix").asText(null);
        validateDeckStorageBinding(c, profileId, prefix);
        Deck d = new Deck();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setName(name);
        d.setCreatedAt(LocalDateTime.now());
        d.setStorageProfileId(profileId);
        d.setStoragePrefix(prefix);
        c.data().mapper(DeckMapper.class).insert(d);
        e.response().json(200, d);
    }

    /** 第240轮·§3 空间密码：设/改卡组口令（仅属主）。 */
    private static void setDeckPassword(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "deck id");
        requireDeck(c, userId, id);
        com.bb_docs.hermitix.learn.model.Deck deck =
                c.data().mapper(DeckMapper.class).findByOwner(id, userId);
        String raw = jsonBody(e).path("password").asText(null);
        try {
            com.bb_docs.hermitix.server.api.security.Passwords.requireStrength(raw);
        } catch (IllegalArgumentException bad) {
            throw new com.bb_docs.hermitix.server.api.http.ApiException(
                    com.bb_docs.hermitix.server.api.http.ErrorCode.VALIDATION, bad.getMessage());
        }
        c.data().mapper(DeckMapper.class).setPassword(id,
                com.bb_docs.hermitix.server.api.security.Passwords.hash(raw));
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("learn:deck:" + id);
        e.response().json(200, Map.of("id", id, "hasPassword", true));
    }

    /** 第240轮：取消卡组口令（仅属主）。 */
    private static void clearDeckPassword(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "deck id");
        requireDeck(c, userId, id);
        c.data().mapper(DeckMapper.class).clearPassword(id);
        com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.revoke("learn:deck:" + id);
        e.response().json(200, Map.of("id", id, "hasPassword", false));
    }

    /** 第240轮：查询是否加锁（只回布尔）。 */
    private static void deckPasswordState(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "deck id");
        requireDeck(c, userId, id);
        com.bb_docs.hermitix.learn.model.Deck deck = c.data().mapper(DeckMapper.class).findByOwner(id, userId);
        e.response().json(200, Map.of("id", id, "hasPassword", deck.isPasswordEnabled()));
    }

    /** 第240轮：解锁 → 签发短期令牌（8h）；错口令 423。 */
    private static void unlockDeck(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "deck id");
        requireDeck(c, userId, id);
        com.bb_docs.hermitix.learn.model.Deck deck = c.data().mapper(DeckMapper.class).findByOwner(id, userId);
        if (!deck.isPasswordEnabled()) {
            e.response().json(200, Map.of("locked", false));
            return;
        }
        String raw = jsonBody(e).path("password").asText(null);
        if (raw == null || !com.bb_docs.hermitix.server.api.security.Passwords.verify(raw, deck.getPasswordHash())) {
            throw new com.bb_docs.hermitix.server.api.http.ApiException(
                    com.bb_docs.hermitix.server.api.http.ErrorCode.LOCKED, "口令不正确");
        }
        String token = com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.issue("learn:deck:" + id);
        e.response().json(200, Map.of("locked", false, "token", token,
                "expiresInSeconds", com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.TTL_SECONDS));
    }

    /** 第240轮：卡组已加锁且未带有效解锁令牌 → 423（listCards/createCard 前置）。 */
    private static void requireDeckUnlocked(HttpExchange e, Ctx c, String userId, String deckId) {
        com.bb_docs.hermitix.learn.model.Deck deck =
                c.data().mapper(DeckMapper.class).findByOwner(deckId, userId);
        if (deck == null || !deck.isPasswordEnabled()) {
            return;
        }
        String token = e.request().header("X-Space-Unlock");
        if (!com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry.valid("learn:deck:" + deckId, token)) {
            throw new com.bb_docs.hermitix.server.api.http.ApiException(
                    com.bb_docs.hermitix.server.api.http.ErrorCode.LOCKED, "卡组已加锁，请先解锁");
        }
    }

    /** 第234轮：卡组存储绑定校验（停用配置拒用；路径禁穿越；与 vision 相册同规则）。 */
    private static void validateDeckStorageBinding(Ctx c, String profileId, String prefix) {
        if (profileId != null && !profileId.isBlank()) {
            var found = c.storageProfiles() == null ? java.util.Optional.<com.bb_docs.hermitix.server.api.storage.StorageProfileView>empty()
                    : c.storageProfiles().find(profileId);
            if (found.isPresent() && !found.get().enabled()) {
                throw new com.bb_docs.hermitix.server.api.http.ApiException(
                        com.bb_docs.hermitix.server.api.http.ErrorCode.VALIDATION, "所选存储配置已停用: " + profileId);
            }
        }
        if (prefix != null && !prefix.isBlank()
                && (prefix.contains("..") || prefix.contains("\\") || prefix.startsWith("/"))) {
            throw new com.bb_docs.hermitix.server.api.http.ApiException(
                    com.bb_docs.hermitix.server.api.http.ErrorCode.VALIDATION, "存储路径非法（禁 .. 反斜杠 开头斜杠）: " + prefix);
        }
    }

    private static void renameDeck(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "deck id");
        String name = jsonBody(e).path("name").asText(null);
        requireNonBlank(name, "name");
        requireDeck(c, userId, id);
        c.data().mapper(DeckMapper.class).update(id, userId, name);
        e.response().json(200, Map.of("id", id, "name", name));
    }

    private static void deleteDeck(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "deck id");
        requireDeck(c, userId, id);
        c.data().mapper(DeckMapper.class).deleteCards(id, userId);
        // LRN-17/G2：级联删除共享成员行（属主删卡组=收回可见性的兜底路径）
        c.data().mapper(com.bb_docs.hermitix.learn.mapper.DeckShareMapper.class).deleteByDeck(id);
        c.data().mapper(DeckMapper.class).delete(id, userId);
        e.response().noContent();
    }

    private static void listCards(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String deckId = e.request().pathVar("id");
        requireNonBlank(deckId, "deck id");
        requireDeck(c, userId, deckId);
        requireDeckUnlocked(e, c, userId, deckId);
        e.response().json(200, c.data().mapper(CardMapper.class).listByDeck(deckId, userId));
    }

    private static void createCard(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String deckId = e.request().pathVar("id");
        requireNonBlank(deckId, "deck id");
        requireDeck(c, userId, deckId);
        requireDeckUnlocked(e, c, userId, deckId);
        JsonNode node = jsonBody(e);
        String front = node.path("front").asText(null);
        String back = node.path("back").asText(null);
        requireNonBlank(front, "front");
        requireNonBlank(back, "back");
        Card card = new Card();
        card.setId(UUID.randomUUID().toString());
        card.setDeckId(deckId);
        card.setUserId(userId);
        card.setFront(front);
        card.setBack(back);
        card.setEase(Sm2.EASE_INIT);
        card.setIntervalDays(0);
        // 2026-12-16：dueAt 截断到整秒——dev01 实证新卡创建后最多 ~0.5s 在复习队列不可见：
        // learn_card.due_at 为秒精度 TIMESTAMP，JDBC（会话时区 Asia/Shanghai）写入时 MySQL 对
        // 分数秒四舍五入（≥.5 进位到下一秒），而队列查询为 due_at <= now——进位边界前查询
        // 拿到空队列（200 OK + items=[]，前端「到期卡片：0 张」假空态）。截断后恒成立
        // truncated(now) <= now，新卡立即可见。评分重排同秒化（「再来」grade=0 间隔 0 天同理）。
        card.setDueAt(LocalDateTime.now().truncatedTo(ChronoUnit.SECONDS));
        card.setCreatedAt(LocalDateTime.now());
        c.data().mapper(CardMapper.class).insert(card);
        e.response().json(200, card);
    }

    private static void updateCard(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "card id");
        JsonNode node = jsonBody(e);
        String front = node.path("front").asText(null);
        String back = node.path("back").asText(null);
        requireNonBlank(front, "front");
        requireNonBlank(back, "back");
        requireCard(c, userId, id);
        c.data().mapper(CardMapper.class).update(id, userId, front, back);
        e.response().json(200, Map.of("id", id, "updated", true));
    }

    private static void deleteCard(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        String id = e.request().pathVar("id");
        requireNonBlank(id, "card id");
        requireCard(c, userId, id);
        c.data().mapper(CardMapper.class).delete(id, userId);
        e.response().noContent();
    }

    // ---------- LE-2 复习队列 + 评级 ----------

    private static void reviewQueue(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        int limit = 50;
        List<Card> due = c.data().mapper(CardMapper.class).dueQueue(userId, LocalDateTime.now(), limit);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", due);
        out.put("count", due.size());
        e.response().json(200, out);
    }

    private static void grade(HttpExchange e, Ctx c) {
        String cardId = e.request().pathVar("cardId");
        requireNonBlank(cardId, "card id");
        String userId = LearnGuard.userIdOf(e, c.auth());
        JsonNode node = jsonBody(e);
        int grade = node.path("grade").isNumber() ? node.path("grade").asInt() : -1;
        if (grade < 0 || grade > 3) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "grade 须为 0~3");
        }
        Card card = c.data().mapper(CardMapper.class).findById(cardId, userId);
        if (card == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "卡片不存在: " + cardId);
        }
        Sm2.Schedule s = Sm2.next(card.getEase(), card.getIntervalDays(), grade,
                LocalDateTime.now().truncatedTo(ChronoUnit.SECONDS));
        c.data().mapper(CardMapper.class).updateSchedule(cardId, userId, s.ease(), s.intervalDays(), s.dueAt());
        ReviewLog log = new ReviewLog();
        log.setId(UUID.randomUUID().toString());
        log.setCardId(cardId);
        log.setUserId(userId);
        log.setGrade(grade);
        log.setReviewedAt(LocalDateTime.now());
        c.data().mapper(ReviewLogMapper.class).insert(log);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("cardId", cardId);
        out.put("grade", grade);
        out.put("ease", s.ease());
        out.put("intervalDays", s.intervalDays());
        out.put("dueAt", s.dueAt().toString());
        e.response().json(200, out);
    }

    // ---------- LE-3 统计 ----------

    private static void stats(HttpExchange e, Ctx c) {
        String userId = LearnGuard.userIdOf(e, c.auth());
        int days = 7;
        List<Map<String, Object>> rows = c.data().mapper(ReviewLogMapper.class).dailyStats(userId, days);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("days", days);
        out.put("items", rows);
        e.response().json(200, out);
    }

    // ---------- 工具 ----------

    /** 卡组归属校验（G16）：findByOwner 即按 user_id 过滤，非属主/不存在一律 404 NOT_FOUND。 */
    private static void requireDeck(Ctx c, String userId, String id) {
        if (c.data().mapper(DeckMapper.class).findByOwner(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "卡组不存在: " + id);
        }
    }

    /** 卡片归属校验（G16）：卡片自带 user_id，按 user_id 过滤；嵌套访问（卡片经卡组）的上层
     *  路由已先过 requireDeck。非属主/不存在一律 404 NOT_FOUND。 */
    private static void requireCard(Ctx c, String userId, String id) {
        if (c.data().mapper(CardMapper.class).findById(id, userId) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "卡片不存在: " + id);
        }
    }

    private static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空");
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static void requireNonBlank(String v, String what) {
        if (v == null || v.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
    }
}
