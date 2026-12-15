package com.bb_docs.hermitix.learn.service;

import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.mapper.DeckShareMapper;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.learn.model.DeckShare;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

/**
 * LRN-17 家庭共享卡组（G2 契约的服务端载体）：按用户成员模型，与客户端 deck_member 投影同构
 * （crates/hermitix-learn 0001_init.sql：uk deck_id+user_id / status active / role viewer）。
 *
 * <p>权限口径（对齐 G16）：
 * · 管理操作（共享/取消/成员列表）= 仅属主——findByOwner 前置校验，非属主一律 404 不泄露存在性；
 * · 读取操作 = 属主或 active 成员——非成员零可见（404，与 LearnOwnershipTest 口径一致）；
 * · 共享不改复习归属：成员仅可读卡片内容（DeckShareService 不提供任何成员写面），
 *   复习队列/评级仍按 learn_card.user_id 既有隔离运行，共享卡组不进成员复习队列。
 *
 * <p>共享为即时生效（服务端无缓存）；「60s 内可见/摘除 ≤1min」为端到端验收口径，
 * 剩余时延预算在客户端同步侧。
 */
public final class DeckShareService {

    /** v1 唯一合法角色：只读。editor 预留（LRN-18 指派共建批次）。 */
    public static final String ROLE_VIEWER = "viewer";
    /** v1 唯一合法状态；取消共享=硬删行（removed tombstone 为客户端 LWW 概念）。 */
    public static final String STATUS_ACTIVE = "active";

    /** 可见卡组 + 归属标志（列表用）。 */
    public record VisibleDeck(Deck deck, boolean owned) {
    }

    /** 共享范围校验结果：卡组 + 当前用户是否属主（详情用）。 */
    public record Access(Deck deck, boolean owned) {
    }

    private DeckShareService() {
    }

    /**
     * 共享范围校验（G16 唯一例外点）：属主直过；否则仅 active 成员；一律不过 → 404。
     * 成员路径经 DeckMapper.findByIdPublic 读卡组元数据——该跨用户读取只允许出现在本方法。
     */
    public static Access requireVisible(DataAccess data, String userId, String deckId) {
        DeckMapper decks = data.mapper(DeckMapper.class);
        Deck owned = decks.findByOwner(deckId, userId);
        if (owned != null) {
            return new Access(owned, true);
        }
        DeckShare share = data.mapper(DeckShareMapper.class).findByDeckAndUser(deckId, userId);
        if (share != null && STATUS_ACTIVE.equals(share.getStatus())) {
            Deck deck = decks.findByIdPublic(deckId);
            if (deck != null) {
                return new Access(deck, false);
            }
        }
        throw new ApiException(ErrorCode.NOT_FOUND, "卡组不存在: " + deckId);
    }

    /** 我的可见卡组：属主卡组在前 + 我作为 active 成员的卡组（属主删卡组已级联删共享行，此处防御性判空）。 */
    public static List<VisibleDeck> visibleDecks(DataAccess data, String userId) {
        List<VisibleDeck> out = new ArrayList<>();
        for (Deck deck : data.mapper(DeckMapper.class).listByUser(userId)) {
            out.add(new VisibleDeck(deck, true));
        }
        for (DeckShare share : data.mapper(DeckShareMapper.class).listActiveByUser(userId)) {
            Deck deck = data.mapper(DeckMapper.class).findByIdPublic(share.getDeckId());
            if (deck != null) {
                out.add(new VisibleDeck(deck, false));
            }
        }
        return out;
    }

    /**
     * 共享（属主）：添加或复活成员（幂等 upsert）。
     * v1 限制：role 仅 viewer；密码锁卡组禁止共享（先移除密码——锁语义优先于共享，避免成员侧 423 歧义）。
     */
    public static DeckShare share(DataAccess data, String ownerUserId, String deckId,
                                 String targetUserId, String role) {
        Deck deck = data.mapper(DeckMapper.class).findByOwner(deckId, ownerUserId);
        if (deck == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "卡组不存在: " + deckId);
        }
        if (deck.isPasswordEnabled()) {
            throw new ApiException(ErrorCode.VALIDATION, "密码锁定的卡组不能共享，请先移除密码");
        }
        if (!ROLE_VIEWER.equals(role)) {
            throw new ApiException(ErrorCode.VALIDATION, "role v1 仅支持 viewer（editor 预留）");
        }
        if (ownerUserId.equals(targetUserId)) {
            throw new ApiException(ErrorCode.VALIDATION, "不能与自己共享卡组");
        }
        DeckShareMapper shares = data.mapper(DeckShareMapper.class);
        DeckShare existing = shares.findByDeckAndUser(deckId, targetUserId);
        LocalDateTime now = LocalDateTime.now();
        DeckShare share = new DeckShare();
        share.setId(existing == null ? UUID.randomUUID().toString() : existing.getId());
        share.setDeckId(deckId);
        share.setOwnerId(ownerUserId);
        share.setUserId(targetUserId);
        share.setRole(role);
        share.setStatus(STATUS_ACTIVE);
        share.setCreatedAt(now);
        share.setUpdatedAt(now);
        shares.upsert(share);
        return share;
    }

    /** 取消共享（属主）：硬删=收回可见性；目标非成员 → 404（属主已证实，不泄露其他信息）。 */
    public static void unshare(DataAccess data, String ownerUserId, String deckId, String targetUserId) {
        Deck deck = data.mapper(DeckMapper.class).findByOwner(deckId, ownerUserId);
        if (deck == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "卡组不存在: " + deckId);
        }
        int removed = data.mapper(DeckShareMapper.class).deleteByDeckAndUser(deckId, targetUserId);
        if (removed == 0) {
            throw new ApiException(ErrorCode.NOT_FOUND, "目标不是该卡组共享成员: " + targetUserId);
        }
    }

    /** 成员列表（属主）：v1 仅 active 行。 */
    public static List<DeckShare> members(DataAccess data, String ownerUserId, String deckId) {
        Deck deck = data.mapper(DeckMapper.class).findByOwner(deckId, ownerUserId);
        if (deck == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "卡组不存在: " + deckId);
        }
        return data.mapper(DeckShareMapper.class).listByDeck(deckId);
    }
}
