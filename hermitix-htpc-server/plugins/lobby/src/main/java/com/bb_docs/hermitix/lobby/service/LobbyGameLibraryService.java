package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.EmulatorProfileMapper;
import com.bb_docs.hermitix.lobby.mapper.FavoriteMapper;
import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.GameTagMapper;
import com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper;
import com.bb_docs.hermitix.lobby.mapper.TagMapper;
import com.bb_docs.hermitix.lobby.mapper.UserGameStateMapper;
import com.bb_docs.hermitix.lobby.model.FavoriteRow;
import com.bb_docs.hermitix.lobby.model.GameFullRow;
import com.bb_docs.hermitix.lobby.model.GameTagRow;
import com.bb_docs.hermitix.lobby.model.GameTagView;
import com.bb_docs.hermitix.lobby.model.JournalEntry;
import com.bb_docs.hermitix.lobby.model.TagRow;
import com.bb_docs.hermitix.lobby.model.UserGameStateRow;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.Instant;
import java.time.LocalDate;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * 游戏域库服务（契约二/三节：B1/B2/B5/B6/B7/B8/B12）。
 *
 * <p>合并目录 = 全局（user_id IS NULL）+ 本人；收藏/标签/状态富化在 Java 侧完成（方言中立）。
 * <p>C8 同源原则：对 games/favorites/tags/game_tags 的每次用户侧写都照 LobbySyncService.push 的
 * entity 口径补 sync_journal 事件（game/favorite/tag/game_tag，payload 蛇形键），保证桌面客户端 pull 一致；
 * user_game_state 不写 journal。
 */
public final class LobbyGameLibraryService {

    private static final Logger LOG = LoggerFactory.getLogger(LobbyGameLibraryService.class);
    private static final ObjectMapper JSON = new ObjectMapper();
    private static final Pattern STEAM_URL = Pattern.compile("store\\.steampowered\\.com/app/(\\d+)");

    /** 游戏状态枚举（契约二 POST /api/games/{id}/status）。 */
    public static final Set<String> GAME_STATUSES = Set.of("unplayed", "playing", "cleared", "dropped");

    /** 合并目录单页候选上限（防御性封顶；过滤+分页在 Java 侧）。 */
    static final int LIBRARY_SCAN_LIMIT = 5000;

    private final DataAccess data;
    private final SteamAppDetailsProvider steam;

    public LobbyGameLibraryService(DataAccess data, SteamAppDetailsProvider steam) {
        this.data = data;
        this.steam = steam;
    }

    // ---------------------------------------------------------------- 合并目录（B1）

    /**
     * 合并目录：全局 + 本人；system/status/source/favorite/q 过滤，limit/offset 分页。
     * 每项含 favorite、tags、hasRom、romSize、romFormat、state（无状态行默认 unplayed/0）。
     */
    public Map<String, Object> library(long userId, String system, String status, String source,
            Boolean favorite, String q, int limit, int offset) {
        List<GameFullRow> rows = data.mapper(GameMapper.class)
                .selectLibraryVisible(userId, blankToNull(system), blankToNull(source), blankToNull(q));
        if (rows.size() > LIBRARY_SCAN_LIMIT) {
            rows = rows.subList(0, LIBRARY_SCAN_LIMIT);
        }
        Map<String, UserGameStateRow> states = stateIndex(userId);
        Set<String> favIds = favoriteIndex(userId);
        Map<String, List<Map<String, Object>>> tagsByGame = tagIndex(userId);

        List<Map<String, Object>> items = new ArrayList<>();
        for (GameFullRow row : rows) {
            Map<String, Object> item = toItem(row, states, favIds, tagsByGame);
            if (favorite != null && favorite != Boolean.TRUE.equals(item.get("favorite"))) {
                continue;
            }
            if (status != null && !status.isBlank() && !status.equals(stateOf(row.id(), states).get("status"))) {
                continue;
            }
            items.add(item);
        }
        int from = Math.max(0, offset);
        int to = Math.min(items.size(), from + Math.max(0, limit));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("items", from >= to ? List.of() : items.subList(from, to));
        out.put("total", items.size());
        out.put("limit", limit);
        out.put("offset", offset);
        return out;
    }

    /** 单个详情（全局或本人；不存在/非本人且非全局 → 404）。 */
    public Map<String, Object> detail(long userId, String id) {
        GameFullRow row = requireVisible(userId, id);
        Map<String, UserGameStateRow> states = stateIndex(userId);
        return toItem(row, states, favoriteIndex(userId), tagIndex(userId));
    }

    // ---------------------------------------------------------------- 条目 CRUD（B2/B5）

    /** 建本人私有 game；source 缺省 manual；补 journal（entity=game）。 */
    public Map<String, Object> create(long userId, Map<String, Object> body) {
        String title = str(body.get("title"));
        if (title == null || title.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "title 必填");
        }
        Instant now = Instant.now();
        GameFullRow row = new GameFullRow(
                UUID.randomUUID().toString(),
                userId,
                title.trim(),
                normalizeTitle(title),
                str(body.get("summary")),
                normalizeReleaseDate(str(body.get("releaseDate"))),
                str(body.get("coverUrl")),
                dbl(body.get("rating")),
                1L,
                false,
                now,
                str(body.get("systemName")),
                str(body.get("source")) == null || str(body.get("source")).isBlank() ? "manual" : str(body.get("source")).trim(),
                blankToNull(str(body.get("steamAppid"))),
                blankToNull(str(body.get("romObjectKey"))),
                blankToNull(str(body.get("romSha256"))),
                lng(body.get("romSize")),
                blankToNull(str(body.get("romFormat"))));
        data.mapper(GameMapper.class).insertFull(row);
        journal(userId, "game", row.id(), "upsert", row.version(), gamePayload(row));
        return toItem(row, Map.of(), Set.of(), Map.of());
    }

    /** 改条目（本人；全局仅 admin，由端点层校验后传 admin=true）；null 字段不改。 */
    public Map<String, Object> update(long userId, boolean admin, String id, Map<String, Object> body) {
        GameFullRow existing = requireVisible(userId, id);
        if (existing.userId() == null && !admin) {
            throw new ApiException(ErrorCode.FORBIDDEN, "全局目录条目仅管理员可改");
        }
        if (existing.userId() != null && existing.userId() != userId) {
            throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + id);
        }
        String title = body.containsKey("title") && str(body.get("title")) != null
                ? str(body.get("title")).trim() : existing.title();
        if (title == null || title.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "title 不能为空");
        }
        String normalized = body.containsKey("normalizedTitle") && str(body.get("normalizedTitle")) != null
                ? str(body.get("normalizedTitle")).trim() : normalizeTitle(title);
        GameFullRow merged = new GameFullRow(
                existing.id(),
                existing.userId(),
                title,
                normalized,
                pick(body, "summary", existing.summary()),
                pickReleaseDate(body, existing),
                pick(body, "coverUrl", existing.coverUrl()),
                body.containsKey("rating") ? (body.get("rating") == null ? null : dbl(body.get("rating"))) : existing.rating(),
                existing.version() + 1,
                false,
                Instant.now(),
                pick(body, "systemName", existing.systemName()),
                pick(body, "source", existing.source()),
                pick(body, "steamAppid", existing.steamAppid()),
                pick(body, "romObjectKey", existing.romObjectKey()),
                pick(body, "romSha256", existing.romSha256()),
                body.containsKey("romSize") ? lng(body.get("romSize")) : existing.romSize(),
                pick(body, "romFormat", existing.romFormat()));
        GameMapper mapper = data.mapper(GameMapper.class);
        if (existing.userId() == null) {
            mapper.updateFullGlobal(merged);
        } else {
            mapper.updateFullUser(merged);
        }
        journal(userId, "game", merged.id(), "upsert", merged.version(), gamePayload(merged));
        return toItem(merged, Map.of(), Set.of(), Map.of());
    }

    /** 软删条目（本人；全局仅 admin）；game_tags 联动软删并补 journal。 */
    public Map<String, Object> delete(long userId, boolean admin, String id) {
        GameFullRow existing = requireVisible(userId, id);
        if (existing.userId() == null) {
            if (!admin) {
                throw new ApiException(ErrorCode.FORBIDDEN, "全局目录条目仅管理员可删");
            }
        } else if (existing.userId() != userId) {
            throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + id);
        }
        GameTagMapper gtMapper = data.mapper(GameTagMapper.class);
        List<GameTagRow> links = gtMapper.selectByGame(id);
        long owner = existing.userId() == null ? userId : existing.userId();
        for (GameTagRow link : links) {
            if (link.deleted()) {
                continue;
            }
            journal(owner, "game_tag", link.gameId() + ":" + link.tagId(), "delete", link.version() + 1,
                    Map.of("game_id", link.gameId(), "tag_id", link.tagId()));
        }
        gtMapper.softDeleteByGame(id);
        GameMapper mapper = data.mapper(GameMapper.class);
        if (existing.userId() == null) {
            mapper.softDeleteGlobal(id);
        } else {
            mapper.softDeleteUser(id, userId);
        }
        Map<String, Object> payload = gamePayload(existing);
        payload.put("deleted", true);
        journal(userId, "game", id, "delete", existing.version() + 1, payload);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("id", id);
        return out;
    }

    // ---------------------------------------------------------------- 游玩状态（B7/B8）

    /** 置状态：upsert user_game_state（不写 journal，契约 C8）。 */
    public Map<String, Object> setStatus(long userId, String gameId, String status) {
        if (status == null || !GAME_STATUSES.contains(status)) {
            throw new ApiException(ErrorCode.VALIDATION, "status 必须为 unplayed/playing/cleared/dropped");
        }
        requireVisible(userId, gameId);
        UserGameStateMapper mapper = data.mapper(UserGameStateMapper.class);
        UserGameStateRow existing = mapper.select(userId, gameId);
        Instant now = Instant.now();
        if (existing == null) {
            mapper.insert(new UserGameStateRow(userId, gameId, status, 0L, null, 1L, now));
        } else {
            mapper.update(new UserGameStateRow(userId, gameId, status, existing.playSeconds(),
                    existing.lastPlayedAt(), existing.version() + 1, now));
        }
        return stateMap(mapper.select(userId, gameId));
    }

    /** 游玩上报：play_seconds 累加、last_played_at=now、unplayed→playing；返回新 state。 */
    public Map<String, Object> recordPlay(long userId, String gameId, long seconds) {
        if (seconds <= 0) {
            throw new ApiException(ErrorCode.VALIDATION, "seconds 必须大于 0");
        }
        requireVisible(userId, gameId);
        UserGameStateMapper mapper = data.mapper(UserGameStateMapper.class);
        if (mapper.select(userId, gameId) == null) {
            mapper.insert(new UserGameStateRow(userId, gameId, "unplayed", 0L, null, 1L, Instant.now()));
        }
        mapper.addPlay(userId, gameId, seconds);
        return stateMap(mapper.select(userId, gameId));
    }

    // ---------------------------------------------------------------- Steam 导入（B12）

    /** 单条导入：appid 或商店 URL；按 steamAppid 去重（本人或全局已存在 → imported=false）。 */
    public Map<String, Object> importSteam(long userId, Object appidOrUrl) {
        String appid = resolveAppid(appidOrUrl);
        GameFullRow duplicate = findBySteamAppid(userId, appid);
        if (duplicate != null) {
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("imported", false);
            out.put("game", toItem(duplicate, Map.of(), Set.of(), Map.of()));
            return out;
        }
        Map<String, Object> details;
        try {
            details = steam.appDetails(appid);
        } catch (RuntimeException failure) {
            throw new ApiException(ErrorCode.EXTERNAL, "Steam 详情拉取失败（appid=" + appid + "）: " + failure.getMessage());
        }
        GameFullRow row = steamRow(userId, appid, details);
        data.mapper(GameMapper.class).insertFull(row);
        journal(userId, "game", row.id(), "upsert", row.version(), gamePayload(row));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("imported", true);
        out.put("game", toItem(row, Map.of(), Set.of(), Map.of()));
        return out;
    }

    /** 批量导入：逐条独立成败，返回 {imported, failed, results}。 */
    public Map<String, Object> importSteamBatch(long userId, List<String> appids) {
        int imported = 0;
        int failed = 0;
        List<Map<String, Object>> results = new ArrayList<>();
        for (String appidOrUrl : appids == null ? List.<String>of() : appids) {
            Map<String, Object> item = new LinkedHashMap<>();
            String appid = null;
            try {
                appid = resolveAppid(appidOrUrl);
                Map<String, Object> one = importSteam(userId, appidOrUrl);
                boolean wasImported = Boolean.TRUE.equals(one.get("imported"));
                if (wasImported) {
                    imported++;
                }
                @SuppressWarnings("unchecked")
                Map<String, Object> game = (Map<String, Object>) one.get("game");
                item.put("appid", appid);
                item.put("ok", true);
                item.put("gameId", game.get("id"));
                item.put("imported", wasImported);
            } catch (RuntimeException failure) {
                failed++;
                item.put("appid", appid == null ? String.valueOf(appidOrUrl) : appid);
                item.put("ok", false);
                item.put("error", String.valueOf(failure.getMessage()));
            }
            results.add(item);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("imported", imported);
        out.put("failed", failed);
        out.put("results", results);
        return out;
    }

    // ---------------------------------------------------------------- 收藏（B6）

    /** 本人收藏列表（含墓碑标记，前端过滤 deleted）。 */
    public List<Map<String, Object>> favorites(long userId) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (FavoriteRow row : data.mapper(FavoriteMapper.class).selectAllByUser(userId)) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("favoriteId", row.id());
            item.put("gameId", row.gameId());
            item.put("deleted", row.deleted());
            out.add(item);
        }
        return out;
    }

    /** 收藏（幂等：已收藏不重复写；墓碑复活按 LWW 递增版本）。 */
    public Map<String, Object> favorite(long userId, String gameId) {
        requireVisible(userId, gameId);
        FavoriteMapper mapper = data.mapper(FavoriteMapper.class);
        FavoriteRow existing = mapper.selectByGameAndUser(gameId, userId);
        Instant now = Instant.now();
        if (existing == null) {
            String favoriteId = UUID.randomUUID().toString();
            mapper.insert(new FavoriteRow(favoriteId, userId, gameId, 1L, false, now));
            journal(userId, "favorite", favoriteId, "upsert", 1L, Map.of("game_id", gameId));
            return favoriteResult(favoriteId, gameId, true);
        }
        if (existing.deleted()) {
            long version = existing.version() + 1;
            mapper.update(new FavoriteRow(existing.id(), userId, gameId, version, false, now));
            journal(userId, "favorite", existing.id(), "upsert", version, Map.of("game_id", gameId));
            return favoriteResult(existing.id(), gameId, true);
        }
        return favoriteResult(existing.id(), gameId, true);
    }

    /** 取消收藏（幂等：无收藏行不报错）。 */
    public Map<String, Object> unfavorite(long userId, String gameId) {
        FavoriteMapper mapper = data.mapper(FavoriteMapper.class);
        FavoriteRow existing = mapper.selectByGameAndUser(gameId, userId);
        if (existing == null) {
            return favoriteResult(null, gameId, false);
        }
        if (!existing.deleted()) {
            long version = existing.version() + 1;
            mapper.updateTombstone(existing.id(), userId, version);
            journal(userId, "favorite", existing.id(), "delete", version, Map.of("game_id", gameId));
        }
        return favoriteResult(existing.id(), gameId, false);
    }

    // ---------------------------------------------------------------- 标签（B6）

    public List<Map<String, Object>> listTags(long userId) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (TagRow row : data.mapper(TagMapper.class).selectActiveByUser(userId)) {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("id", row.id());
            item.put("name", row.name());
            item.put("color", row.color());
            out.add(item);
        }
        return out;
    }

    public Map<String, Object> createTag(long userId, String name, String color) {
        if (name == null || name.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "name 必填");
        }
        if (name.trim().length() > 64) {
            throw new ApiException(ErrorCode.VALIDATION, "标签名过长（最大 64 字符）");
        }
        String colorChecked = requireColor(color);
        TagRow row = new TagRow(UUID.randomUUID().toString(), userId, name.trim(), colorChecked, 1L, false, Instant.now());
        data.mapper(TagMapper.class).insert(row);
        journal(userId, "tag", row.id(), "upsert", row.version(), tagPayload(row));
        return tagResult(row);
    }

    public Map<String, Object> updateTag(long userId, String id, String name, String color) {
        TagRow existing = data.mapper(TagMapper.class).selectByIdAndUser(id, userId);
        if (existing == null || existing.deleted()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在: " + id);
        }
        String mergedName = name == null || name.isBlank() ? existing.name() : name.trim();
        if (mergedName.length() > 64) {
            throw new ApiException(ErrorCode.VALIDATION, "标签名过长（最大 64 字符）");
        }
        String mergedColor = color == null ? existing.color() : requireColor(color);
        TagRow merged = new TagRow(existing.id(), userId, mergedName, mergedColor,
                existing.version() + 1, false, Instant.now());
        data.mapper(TagMapper.class).update(merged);
        journal(userId, "tag", merged.id(), "upsert", merged.version(), tagPayload(merged));
        return tagResult(merged);
    }

    /** 删标签 + game_tags 联动软删（均补 journal）。 */
    public Map<String, Object> deleteTag(long userId, String id) {
        TagRow existing = data.mapper(TagMapper.class).selectByIdAndUser(id, userId);
        if (existing == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在: " + id);
        }
        if (!existing.deleted()) {
            GameTagMapper gtMapper = data.mapper(GameTagMapper.class);
            for (GameTagRow link : gtMapper.selectByTag(id)) {
                if (link.deleted()) {
                    continue;
                }
                journal(userId, "game_tag", link.gameId() + ":" + link.tagId(), "delete", link.version() + 1,
                        Map.of("game_id", link.gameId(), "tag_id", link.tagId()));
            }
            gtMapper.softDeleteByTag(id);
            long version = existing.version() + 1;
            data.mapper(TagMapper.class).updateTombstone(id, userId, version);
            journal(userId, "tag", id, "delete", version, tagPayload(existing));
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "deleted");
        out.put("id", id);
        return out;
    }

    /** 绑定：tag 必须本人、game 必须可见（全局或本人）。 */
    public Map<String, Object> bindTag(long userId, String gameId, String tagId) {
        requireOwnTag(userId, tagId);
        requireVisible(userId, gameId);
        GameTagMapper mapper = data.mapper(GameTagMapper.class);
        GameTagRow existing = mapper.select(gameId, tagId);
        if (existing == null) {
            mapper.insert(gameId, tagId, false);
            journal(userId, "game_tag", gameId + ":" + tagId, "upsert", 1L,
                    Map.of("game_id", gameId, "tag_id", tagId));
        } else {
            long version = existing.version() + 1;
            mapper.update(gameId, tagId, version, false);
            journal(userId, "game_tag", gameId + ":" + tagId, "upsert", version,
                    Map.of("game_id", gameId, "tag_id", tagId));
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("gameId", gameId);
        out.put("tagId", tagId);
        return out;
    }

    /** 解绑（幂等：无关联或已墓碑不报错）。 */
    public Map<String, Object> unbindTag(long userId, String gameId, String tagId) {
        requireOwnTag(userId, tagId);
        requireVisible(userId, gameId);
        GameTagMapper mapper = data.mapper(GameTagMapper.class);
        GameTagRow existing = mapper.select(gameId, tagId);
        if (existing != null && !existing.deleted()) {
            long version = existing.version() + 1;
            mapper.update(gameId, tagId, version, true);
            journal(userId, "game_tag", gameId + ":" + tagId, "delete", version,
                    Map.of("game_id", gameId, "tag_id", tagId));
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("gameId", gameId);
        out.put("tagId", tagId);
        out.put("status", "unbound");
        return out;
    }

    // ---------------------------------------------------------------- 内部工具

    /** 可见性校验：全局或本人、未软删；否则 404。 */
    private GameFullRow requireVisible(long userId, String id) {
        GameFullRow row = data.mapper(GameMapper.class).selectFullById(id);
        if (row == null || row.deleted()) {
            throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + id);
        }
        if (row.userId() != null && row.userId() != userId) {
            throw new ApiException(ErrorCode.NOT_FOUND, "游戏不存在: " + id);
        }
        return row;
    }

    private void requireOwnTag(long userId, String tagId) {
        Long owner = data.mapper(TagMapper.class).selectUserIdById(tagId);
        if (owner == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "标签不存在: " + tagId);
        }
        if (owner != userId) {
            throw new ApiException(ErrorCode.FORBIDDEN, "只能使用本人的标签");
        }
    }

    private GameFullRow findBySteamAppid(long userId, String appid) {
        GameFullRow own = data.mapper(GameMapper.class).selectBySteamAppidAndUser(appid, userId);
        return own != null ? own : data.mapper(GameMapper.class).selectBySteamAppidGlobal(appid);
    }

    private static String resolveAppid(Object appidOrUrl) {
        String raw = str(appidOrUrl);
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.VALIDATION, "appid 或 url 必填");
        }
        raw = raw.trim();
        if (raw.matches("\\d{1,10}")) {
            return raw;
        }
        Matcher matcher = STEAM_URL.matcher(raw);
        if (matcher.find()) {
            return matcher.group(1);
        }
        throw new ApiException(ErrorCode.VALIDATION, "无法解析 Steam appid: " + raw);
    }

    private GameFullRow steamRow(long userId, String appid, Map<String, Object> details) {
        String name = str(details.get("name"));
        return new GameFullRow(
                UUID.randomUUID().toString(),
                userId,
                name == null || name.isBlank() ? "Steam App " + appid : name.trim(),
                normalizeTitle(name == null || name.isBlank() ? "Steam App " + appid : name),
                str(details.get("shortDescription")),
                normalizeReleaseDate(str(details.get("releaseDate"))),
                str(details.get("headerImage")),
                null,
                1L,
                false,
                Instant.now(),
                null,
                "steam",
                appid,
                null, null, null, null);
    }

    private Map<String, UserGameStateRow> stateIndex(long userId) {
        Map<String, UserGameStateRow> out = new LinkedHashMap<>();
        for (UserGameStateRow row : data.mapper(UserGameStateMapper.class).selectByUser(userId)) {
            out.put(row.gameId(), row);
        }
        return out;
    }

    private Set<String> favoriteIndex(long userId) {
        Set<String> out = new LinkedHashSet<>();
        for (FavoriteRow row : data.mapper(FavoriteMapper.class).selectAllByUser(userId)) {
            if (!row.deleted()) {
                out.add(row.gameId());
            }
        }
        return out;
    }

    private Map<String, List<Map<String, Object>>> tagIndex(long userId) {
        Map<String, List<Map<String, Object>>> out = new LinkedHashMap<>();
        for (GameTagView view : data.mapper(GameTagMapper.class).selectActiveViewsByUser(userId)) {
            Map<String, Object> tag = new LinkedHashMap<>();
            tag.put("id", view.tagId());
            tag.put("name", view.name());
            out.computeIfAbsent(view.gameId(), k -> new ArrayList<>()).add(tag);
        }
        return out;
    }

    private Map<String, Object> toItem(GameFullRow row, Map<String, UserGameStateRow> states,
            Set<String> favIds, Map<String, List<Map<String, Object>>> tagsByGame) {
        Map<String, Object> item = new LinkedHashMap<>();
        item.put("id", row.id());
        item.put("userId", row.userId());
        item.put("title", row.title());
        item.put("summary", row.summary());
        item.put("releaseDate", row.releaseDate());
        item.put("coverUrl", row.coverUrl());
        item.put("rating", row.rating());
        item.put("systemName", row.systemName());
        item.put("source", row.source());
        item.put("steamAppid", row.steamAppid());
        item.put("version", row.version());
        item.put("updatedAt", row.updatedAt());
        item.put("hasRom", row.romObjectKey() != null && !row.romObjectKey().isBlank());
        item.put("romSize", row.romSize());
        item.put("romFormat", row.romFormat());
        item.put("favorite", favIds.contains(row.id()));
        item.put("tags", tagsByGame.getOrDefault(row.id(), List.of()));
        item.put("state", stateOf(row.id(), states));
        return item;
    }

    private static Map<String, Object> stateOf(String gameId, Map<String, UserGameStateRow> states) {
        return stateMap(states.get(gameId));
    }

    private static Map<String, Object> stateMap(UserGameStateRow row) {
        Map<String, Object> state = new LinkedHashMap<>();
        if (row == null) {
            state.put("status", "unplayed");
            state.put("playSeconds", 0L);
            state.put("lastPlayedAt", null);
            return state;
        }
        state.put("status", row.status());
        state.put("playSeconds", row.playSeconds());
        state.put("lastPlayedAt", row.lastPlayedAt());
        return state;
    }

    private static Map<String, Object> tagResult(TagRow row) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", row.id());
        out.put("name", row.name());
        out.put("color", row.color());
        return out;
    }

    private static Map<String, Object> favoriteResult(String favoriteId, String gameId, boolean favorite) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("gameId", gameId);
        out.put("favoriteId", favoriteId);
        out.put("favorite", favorite);
        return out;
    }

    private static Map<String, Object> tagPayload(TagRow row) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("name", row.name());
        payload.put("color", row.color());
        return payload;
    }

    private static Map<String, Object> gamePayload(GameFullRow row) {
        Map<String, Object> payload = new LinkedHashMap<>();
        payload.put("title", row.title());
        payload.put("normalized_title", row.normalizedTitle());
        payload.put("summary", row.summary());
        payload.put("release_date", row.releaseDate());
        payload.put("cover_url", row.coverUrl());
        payload.put("rating", row.rating());
        payload.put("system_name", row.systemName());
        payload.put("source", row.source());
        payload.put("steam_appid", row.steamAppid());
        payload.put("rom_object_key", row.romObjectKey());
        payload.put("rom_sha256", row.romSha256());
        payload.put("rom_size", row.romSize());
        payload.put("rom_format", row.romFormat());
        return payload;
    }

    /** C8 同源：用户侧写补 sync_journal（entity 口径照 LobbySyncService.push）。 */
    private void journal(long userId, String entity, String entityId, String op, long version, Map<String, Object> payload) {
        String json;
        try {
            json = JSON.writeValueAsString(payload);
        } catch (Exception failure) {
            LOG.warn("journal payload 序列化失败 entity={} id={}: {}", entity, entityId, failure.getMessage());
            json = "{}";
        }
        data.mapper(SyncJournalMapper.class).append(JournalEntry.of(userId, entity, entityId, op, version, json));
    }

    private static String normalizeTitle(String title) {
        return title == null ? "" : title.trim().toLowerCase(Locale.ROOT);
    }

    /** release_date 列为 DATE：仅接受可解析为 ISO 的值，其余（如 Steam "Feb 12, 2004"）转 ISO 或置 null。 */
    private static String normalizeReleaseDate(String raw) {
        if (raw == null || raw.isBlank()) {
            return null;
        }
        String value = raw.trim();
        try {
            return LocalDate.parse(value, DateTimeFormatter.ISO_LOCAL_DATE).toString();
        } catch (Exception ignored) {
            // 继续尝试常见 Steam 日期格式
        }
        String[] patterns = {"MMM d, yyyy", "MMM d yyyy", "d MMM yyyy", "d MMMM yyyy", "yyyy"};
        for (String pattern : patterns) {
            try {
                if (pattern.equals("yyyy")) {
                    int year = Integer.parseInt(value);
                    return LocalDate.of(year, 1, 1).toString();
                }
                return LocalDate.parse(value, DateTimeFormatter.ofPattern(pattern, Locale.ENGLISH)).toString();
            } catch (Exception ignored) {
                // 下一种格式
            }
        }
        return null;
    }

    private static String pick(Map<String, Object> body, String key, String fallback) {
        if (!body.containsKey(key)) {
            return fallback;
        }
        String value = str(body.get(key));
        return value == null ? null : value;
    }

    private static String pickReleaseDate(Map<String, Object> body, GameFullRow existing) {
        if (!body.containsKey("releaseDate")) {
            return existing.releaseDate();
        }
        return normalizeReleaseDate(str(body.get("releaseDate")));
    }

    private static String requireColor(String color) {
        if (color == null || color.isBlank()) {
            return null;
        }
        if (color.trim().length() > 16) {
            throw new ApiException(ErrorCode.VALIDATION, "color 过长（最大 16 字符）");
        }
        return color.trim();
    }

    private static String blankToNull(String value) {
        return value == null || value.isBlank() ? null : value.trim();
    }

    private static String str(Object value) {
        return value == null ? null : String.valueOf(value);
    }

    private static Double dbl(Object value) {
        if (value instanceof Number number) {
            return number.doubleValue();
        }
        if (value instanceof String text && !text.isBlank()) {
            try {
                return Double.parseDouble(text.trim());
            } catch (NumberFormatException ignored) {
                return null;
            }
        }
        return null;
    }

    private static Long lng(Object value) {
        if (value instanceof Number number) {
            return number.longValue();
        }
        if (value instanceof String text && !text.isBlank()) {
            try {
                return Long.parseLong(text.trim());
            } catch (NumberFormatException ignored) {
                return null;
            }
        }
        return null;
    }
}
