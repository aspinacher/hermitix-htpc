package com.bb_docs.hermitix.learn.service;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.JsonNode;

import java.time.LocalDateTime;
import java.time.format.DateTimeParseException;
import java.time.temporal.ChronoUnit;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * LRN-16 卡组导入导出（SC-L08 文本备份）：无状态 JSON 载荷，无新表、无迁移。
 *
 * <p>验收对齐（卷3 §6.1）：导出 UTF-8 文本；导出→导入往返内容一致率 100%；
 * 导出文件不含 token/隐私字段——载荷只含卡组名 + 卡片 front/back 与调度字段
 * （ease/intervalDays/dueAt，基线「可选」口径：导入端缺省回退初值），
 * 绝不含 userId/卡组 id/卡片 id/passwordHash/存储绑定/复习流水。
 *
 * <p>导入原子性：data-plugin mapper 为方法级 autoCommit 会话（inTx 不包裹 mapper 调用），
 * 故采用「全量校验先行、校验通过才落库」——任何校验失败（400）保证零写入；
 * 重名策略（需求未定 → 自动加后缀）：同名存在时依次尝试 "名 (2)".."名 (51)"，
 * 50 个候选耗尽仍重名 → 409 CONFLICT。
 */
public final class DeckTransfer {

    /** 导出格式标识（导入精确匹配；改格式=升 formatVersion，字段演进不升版本只加可选字段）。 */
    public static final String FORMAT = "hermitix-learn-deck";
    /** 格式版本：v1 = 卡组静态内容 + 卡片调度可选字段。 */
    public static final int FORMAT_VERSION = 1;
    /** 单次导入卡片上限（对齐 LRN-19 同步收敛 <2000 卡口径，防超大载荷）。 */
    public static final int MAX_IMPORT_CARDS = 2000;
    /** 重名后缀候选数：" (2)".." (51)" 共 50 个；耗尽 → 409。 */
    public static final int MAX_NAME_ATTEMPTS = 50;

    /** 与 learn_card 列宽一致（front VARCHAR(1000)/back VARCHAR(2000)/deck name VARCHAR(255)）。 */
    public static final int FRONT_MAX = 1000;
    public static final int BACK_MAX = 2000;
    public static final int NAME_MAX = 255;
    /** intervalDays 上限（约 100 年，防 INT 溢出与荒谬值）。 */
    static final int INTERVAL_MAX = 36500;

    /** 导入计划（全量校验产物）：目标卡组名 + 卡片行（调度字段已带缺省回退值）。 */
    public record CardRow(String front, String back, int ease, int intervalDays, LocalDateTime dueAt) {
    }

    public record ImportPlan(String name, List<CardRow> cards) {
    }

    private DeckTransfer() {
    }

    /** 导出载荷：键序固定（format/formatVersion/exportedAt/deck/cards），时间一律 ISO-8601 本地字符串。 */
    public static Map<String, Object> buildExport(Deck deck, List<Card> cards) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("format", FORMAT);
        out.put("formatVersion", FORMAT_VERSION);
        out.put("exportedAt", LocalDateTime.now().truncatedTo(ChronoUnit.SECONDS).toString());
        Map<String, Object> deckMeta = new LinkedHashMap<>();
        deckMeta.put("name", deck.getName());
        out.put("deck", deckMeta);
        List<Map<String, Object>> cardItems = new ArrayList<>();
        for (Card card : cards) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("front", card.getFront());
            item.put("back", card.getBack());
            item.put("ease", card.getEase());
            item.put("intervalDays", card.getIntervalDays());
            item.put("dueAt", card.getDueAt() == null ? null : card.getDueAt().toString());
            cardItems.add(item);
        }
        out.put("cards", cardItems);
        return out;
    }

    /** 导入解析 + 全量校验（任何失败抛 400，绝不部分通过）。未知字段忽略（向前兼容）。 */
    public static ImportPlan parseImport(JsonNode root) {
        if (root == null || !root.isObject()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "导入载荷须为 JSON 对象");
        }
        String format = root.path("format").asText(null);
        if (!FORMAT.equals(format)) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "format 不匹配: 期望 " + FORMAT + " 实际 " + format);
        }
        JsonNode versionNode = root.get("formatVersion");
        int version = versionNode != null && versionNode.isIntegralNumber() ? versionNode.asInt() : -1;
        if (version != FORMAT_VERSION) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "不支持的 formatVersion: " + version + "（当前支持 " + FORMAT_VERSION + "）");
        }
        String name = textAt(root.path("deck"), "name", "deck.name", NAME_MAX);
        JsonNode cards = root.get("cards");
        if (cards == null || !cards.isArray()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "cards 须为数组");
        }
        if (cards.size() > MAX_IMPORT_CARDS) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "单次导入卡片上限 " + MAX_IMPORT_CARDS + " 张");
        }
        List<CardRow> rows = new ArrayList<>();
        for (int i = 0; i < cards.size(); i++) {
            rows.add(parseCard(cards.get(i), i));
        }
        return new ImportPlan(name, rows);
    }

    /** 重名解析：无冲突原名；有冲突按 " (n)" 序试；耗尽 → 409。 */
    public static String resolveName(String baseName, List<Deck> existing) {
        Set<String> taken = new LinkedHashSet<>();
        for (Deck deck : existing) {
            taken.add(deck.getName());
        }
        if (!taken.contains(baseName)) {
            return baseName;
        }
        for (int n = 2; n <= MAX_NAME_ATTEMPTS + 1; n++) {
            String candidate = baseName + " (" + n + ")";
            if (!taken.contains(candidate)) {
                return candidate;
            }
        }
        throw new ApiException(ErrorCode.CONFLICT,
                "同名卡组已存在且 " + MAX_NAME_ATTEMPTS + " 个后缀候选耗尽，请先清理");
    }

    /** 执行导入：新建卡组（属主=导入者，调度按载荷或默认）+ 逐卡插入。调用前必须 parseImport 全量通过。 */
    public static Deck applyImport(DataAccess data, String userId, ImportPlan plan) {
        DeckMapper decks = data.mapper(DeckMapper.class);
        CardMapper cards = data.mapper(CardMapper.class);
        String name = resolveName(plan.name(), decks.listByUser(userId));
        LocalDateTime now = LocalDateTime.now();
        LocalDateTime dueDefault = now.truncatedTo(ChronoUnit.SECONDS);
        Deck deck = new Deck();
        deck.setId(UUID.randomUUID().toString());
        deck.setUserId(userId);
        deck.setName(name);
        deck.setCreatedAt(now);
        decks.insert(deck);
        for (CardRow row : plan.cards()) {
            Card card = new Card();
            card.setId(UUID.randomUUID().toString());
            card.setDeckId(deck.getId());
            card.setUserId(userId);
            card.setFront(row.front());
            card.setBack(row.back());
            card.setEase(row.ease());
            card.setIntervalDays(row.intervalDays());
            card.setDueAt(row.dueAt() == null ? dueDefault : row.dueAt());
            card.setCreatedAt(now);
            cards.insert(card);
        }
        return deck;
    }

    private static CardRow parseCard(JsonNode node, int index) {
        String what = "cards[" + index + "]";
        if (node == null || !node.isObject()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 须为对象");
        }
        String front = textAt(node, "front", what + ".front", FRONT_MAX);
        String back = textAt(node, "back", what + ".back", BACK_MAX);
        int ease = optionalInt(node, "ease", what + ".ease", Sm2.EASE_MIN, Sm2.EASE_MAX, Sm2.EASE_INIT);
        int intervalDays = optionalInt(node, "intervalDays", what + ".intervalDays", 0, INTERVAL_MAX, 0);
        LocalDateTime dueAt = optionalDateTime(node, "dueAt", what + ".dueAt");
        return new CardRow(front, back, ease, intervalDays, dueAt);
    }

    private static String textAt(JsonNode node, String field, String what, int max) {
        JsonNode value = node.get(field);
        if (value == null || value.isNull()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "缺少 " + what);
        }
        if (!value.isTextual()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 须为文本");
        }
        String text = value.asText();
        if (text.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 不得为空");
        }
        if (text.length() > max) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 超长（上限 " + max + "）");
        }
        return text;
    }

    private static int optionalInt(JsonNode node, String field, String what, int min, int max, int fallback) {
        JsonNode value = node.get(field);
        if (value == null || value.isNull()) {
            return fallback;
        }
        if (!value.isNumber() || !value.isIntegralNumber()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 须为整数");
        }
        int number = value.asInt();
        if (number < min || number > max) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 须在 [" + min + ", " + max + "]");
        }
        return number;
    }

    private static LocalDateTime optionalDateTime(JsonNode node, String field, String what) {
        JsonNode value = node.get(field);
        if (value == null || value.isNull()) {
            return null;
        }
        if (!value.isTextual()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 须为 ISO-8601 本地时间文本");
        }
        try {
            return LocalDateTime.parse(value.asText());
        } catch (DateTimeParseException malformed) {
            throw new ApiException(ErrorCode.BAD_REQUEST, what + " 不是合法 ISO-8601 本地时间");
        }
    }
}
