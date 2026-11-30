package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.EmulatorProfileMapper;
import com.bb_docs.hermitix.lobby.mapper.FavoriteMapper;
import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.mapper.GameTagMapper;
import com.bb_docs.hermitix.lobby.mapper.SyncJournalMapper;
import com.bb_docs.hermitix.lobby.mapper.TagMapper;
import com.bb_docs.hermitix.lobby.model.EmulatorProfileRow;
import com.bb_docs.hermitix.lobby.model.FavoriteRow;
import com.bb_docs.hermitix.lobby.model.GameRow;
import com.bb_docs.hermitix.lobby.model.GameTagRow;
import com.bb_docs.hermitix.lobby.model.JournalEntry;
import com.bb_docs.hermitix.lobby.model.JournalRow;
import com.bb_docs.hermitix.lobby.model.TagRow;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * 同步域服务（FP-L03）：push（LWW + force + journal）/ pull（按租户增量 + 全量快照）。
 *
 * <p>S1 修复：
 * <ul>
 *   <li><b>L-4 租户隔离</b>：journal 一律写 user_id；pull 返回请求者私有数据及 user_id=0
 *       的全局目录事件，games 快照同时包含全局目录与请求者私有条目，不混入其他租户数据；</li>
 *   <li><b>L-10 未知实体显式拒绝</b>：push 遇到未知 entity 直接抛错并回报 rejects，
 *       不再静默落到默认分支丢弃数据。</li>
 * </ul>
 *
 * <p>LWW 语义：同实体以 version 大者为准；force=true 时无条件覆盖（用于冲突人工裁决）。
 */
public final class LobbySyncService {

    private static final Logger LOG = LoggerFactory.getLogger(LobbySyncService.class);
    private static final ObjectMapper JSON = new ObjectMapper();

    /** 可同步实体白名单（未知实体一律 reject，L-10）。 */
    public static final Set<String> SUPPORTED_ENTITIES = Set.of("game", "favorite", "tag", "game_tag", "emulator_profile");

    private final DataAccess data;

    public LobbySyncService(DataAccess data) {
        this.data = data;
    }

    /** push 结果：applied/rejected 明细。 */
    public record PushResult(int applied, int rejected, List<String> rejects) {
    }

    /** pull 结果：各实体快照 + 游标。 */
    public record PullResult(Map<String, List<?>> entities, long cursor) {
    }

    /**
     * 推送一批变更。
     *
     * @param userId  归属租户（journal 落 user_id，L-4）
     * @param changes 变更列表：每项含 entity/entity_id/op/version/payload
     * @param force   是否强制覆盖（忽略 LWW 版本比较）
     */
    public PushResult push(long userId, List<Map<String, Object>> changes, boolean force) {
        int applied = 0;
        List<String> rejects = new ArrayList<>();
        for (Map<String, Object> change : changes) {
            String entity = str(change.get("entity"));
            String entityId = str(change.get("entity_id"));
            String op = str(change.get("op"));
            if (entity == null || !SUPPORTED_ENTITIES.contains(entity)) {
                // L-10：未知实体显式拒绝，不再静默丢弃
                rejects.add("unknown entity: " + entity);
                continue;
            }
            if (entityId == null || entityId.isBlank()) {
                rejects.add("missing entity_id for entity: " + entity);
                continue;
            }
            long version = num(change.get("version"), 1L);
            JsonNode payload = change.get("payload") instanceof JsonNode node ? node : JSON.valueToTree(change.get("payload"));
            try {
                applyOne(userId, entity, entityId, op == null ? "upsert" : op, version, payload, force);
                applied++;
            } catch (RuntimeException failure) {
                LOG.warn("push 失败 entity={} id={} err={}", entity, entityId, failure.getMessage());
                rejects.add(entity + "/" + entityId + ": " + failure.getMessage());
            }
        }
        return new PushResult(applied, rejects.size(), rejects);
    }

    private void applyOne(long userId, String entity, String entityId, String op, long version,
            JsonNode payload, boolean force) {
        boolean deleted = "delete".equalsIgnoreCase(op) || "tombstone".equalsIgnoreCase(op)
                || (payload != null && payload.path("deleted").asBoolean(false));
        switch (entity) {
            case "game" -> applyGame(userId, entityId, version, payload, deleted, force);
            case "favorite" -> applyFavorite(userId, entityId, version, payload, deleted, force);
            case "tag" -> applyTag(userId, entityId, version, payload, deleted, force);
            case "game_tag" -> applyGameTag(userId, entityId, payload, deleted);
            case "emulator_profile" -> applyEmulatorProfile(userId, entityId, version, payload, deleted, force);
            default -> throw new IllegalArgumentException("unknown entity: " + entity);
        }
    }

    private void applyGame(long userId, String id, long version, JsonNode p, boolean deleted, boolean force) {
        GameMapper mapper = data.mapper(GameMapper.class);
        GameRow existing = mapper.selectByIdAndUser(id, userId);
        if (existing != null && !force && existing.version() >= version) {
            return; // LWW：本地版本更新则忽略
        }
        if (existing == null) {
            if (deleted) {
                mapper.insertTombstone(id, userId, version);
            } else {
                GameRow row = new GameRow(id, userId, p.path("title").asText(""), p.path("normalized_title").asText(""),
                        p.path("summary").asText(null), p.path("release_date").asText(null), p.path("cover_url").asText(null),
                        ratingOf(p), version, false, Instant.now());
                mapper.insertUserGame(row);
            }
        } else {
            if (deleted) {
                mapper.updateTombstone(id, userId, version);
            } else {
                GameRow row = new GameRow(id, userId, p.path("title").asText(existing.title()),
                        p.path("normalized_title").asText(existing.normalizedTitle()),
                        p.path("summary").asText(existing.summary()), p.path("release_date").asText(existing.releaseDate()),
                        p.path("cover_url").asText(existing.coverUrl()),
                        ratingOf(p, existing.rating()),
                        version, false, Instant.now());
                mapper.updateUserGame(row);
            }
        }
        journal(userId, "game", id, deleted ? "delete" : "upsert", version, p);
    }

    private void applyFavorite(long userId, String id, long version, JsonNode p, boolean deleted, boolean force) {
        FavoriteMapper mapper = data.mapper(FavoriteMapper.class);
        FavoriteRow existing = mapper.selectByIdAndUser(id, userId);
        if (existing != null && !force && existing.version() >= version) {
            return;
        }
        if (existing == null) {
            if (deleted) {
                mapper.insertTombstone(id, userId, version);
            } else {
                mapper.insert(new FavoriteRow(id, userId, p.path("game_id").asText(""), version, false, Instant.now()));
            }
        } else if (deleted) {
            mapper.updateTombstone(id, userId, version);
        } else {
            mapper.update(new FavoriteRow(id, userId, p.path("game_id").asText(existing.gameId()), version, false, Instant.now()));
        }
        journal(userId, "favorite", id, deleted ? "delete" : "upsert", version, p);
    }

    private void applyTag(long userId, String id, long version, JsonNode p, boolean deleted, boolean force) {
        TagMapper mapper = data.mapper(TagMapper.class);
        TagRow existing = mapper.selectByIdAndUser(id, userId);
        if (existing != null && !force && existing.version() >= version) {
            return;
        }
        if (existing == null) {
            if (deleted) {
                mapper.insertTombstone(id, userId, version);
            } else {
                mapper.insert(new TagRow(id, userId, p.path("name").asText(""), p.path("color").asText(null), version, false, Instant.now()));
            }
        } else if (deleted) {
            mapper.updateTombstone(id, userId, version);
        } else {
            mapper.update(new TagRow(id, userId, p.path("name").asText(existing.name()), p.path("color").asText(existing.color()),
                    version, false, Instant.now()));
        }
        journal(userId, "tag", id, deleted ? "delete" : "upsert", version, p);
    }

    private void applyGameTag(long userId, String compositeId, JsonNode p, boolean deleted) {
        // 复合主键 gameId:tagId
        String gameId = p.path("game_id").asText(null);
        String tagId = p.path("tag_id").asText(null);
        if (gameId == null || tagId == null) {
            int idx = compositeId.indexOf(':');
            if (idx <= 0) {
                throw new IllegalArgumentException("game_tag 需要 game_id/tag_id");
            }
            gameId = compositeId.substring(0, idx);
            tagId = compositeId.substring(idx + 1);
        }
        GameRow game = data.mapper(GameMapper.class).selectById(gameId);
        TagRow tag = data.mapper(TagMapper.class).selectByIdAndUser(tagId, userId);
        if (game == null || (game.userId() != null && game.userId() != userId) || tag == null) {
            throw new IllegalArgumentException("game_tag 归属校验失败");
        }
        GameTagMapper mapper = data.mapper(GameTagMapper.class);
        GameTagRow existing = mapper.select(gameId, tagId);
        long appliedVersion = existing == null ? 1L : existing.version() + 1L;
        if (existing == null) {
            mapper.insert(gameId, tagId, deleted);
        } else {
            // 04 §5：关联实体采用服务端单调版本；相同客户端版本的删除与复活也必须应用。
            mapper.update(gameId, tagId, appliedVersion, deleted);
        }
        journal(userId, "game_tag", gameId + ":" + tagId, deleted ? "delete" : "upsert", appliedVersion, p);
    }

    private void applyEmulatorProfile(long userId, String id, long version, JsonNode p, boolean deleted, boolean force) {
        EmulatorProfileMapper mapper = data.mapper(EmulatorProfileMapper.class);
        EmulatorProfileRow existing = mapper.selectByIdAndUser(id, userId);
        if (existing != null && !force && existing.version() >= version) {
            return;
        }
        if (existing == null) {
            if (deleted) {
                mapper.insertTombstone(id, userId, version);
            } else {
                mapper.insert(new EmulatorProfileRow(id, userId, p.path("name").asText(""), p.path("system_name").asText(""),
                        p.path("os").asText("windows"), p.path("arch").asText("x64"), p.path("executable_path").asText(null),
                        p.path("args_template").asText(null), p.path("rom_extensions").asText(null),
                        p.path("launch_mode").asText("direct"), version, false, Instant.now()));
            }
        } else if (deleted) {
            mapper.updateTombstone(id, userId, version);
        } else {
            mapper.update(new EmulatorProfileRow(id, userId, p.path("name").asText(existing.name()),
                    p.path("system_name").asText(existing.systemName()), p.path("os").asText(existing.os()),
                    p.path("arch").asText(existing.arch()), p.path("executable_path").asText(existing.executablePath()),
                    p.path("args_template").asText(existing.argsTemplate()), p.path("rom_extensions").asText(existing.romExtensions()),
                    p.path("launch_mode").asText(existing.launchMode()), version, false, Instant.now()));
        }
        journal(userId, "emulator_profile", id, deleted ? "delete" : "upsert", version, p);
    }

    private void journal(long userId, String entity, String entityId, String op, long version, JsonNode payload) {
        String json = payload == null ? "{}" : payload.toString();
        data.mapper(SyncJournalMapper.class).append(
                JournalEntry.of(userId, entity, entityId, op, version, json));
    }

    /**
     * 拉取增量/全量快照（按租户隔离，L-4）。
     *
     * @param userId  请求者（只返回其 own 数据）
     * @param cursor  游标（journal id；0 = 全量快照）
     * @param limit   单实体上限
     */
    public PullResult pull(long userId, long cursor, int limit) {
        SyncJournalMapper journal = data.mapper(SyncJournalMapper.class);
        Map<String, List<?>> entities = new LinkedHashMap<>();
        if (cursor <= 0) {
            entities.put("games", data.mapper(GameMapper.class).selectSnapshotVisible(userId, limit));
            entities.put("favorites", data.mapper(FavoriteMapper.class).selectSnapshotByUser(userId, limit));
            entities.put("tags", data.mapper(TagMapper.class).selectSnapshotByUser(userId, limit));
            entities.put("game_tags", data.mapper(GameTagMapper.class).selectSnapshotByTagUser(userId, limit));
            entities.put("emulator_profiles", data.mapper(EmulatorProfileMapper.class).selectSnapshotByUser(userId, limit));
            // 全量快照也给出空的 changes 键，保证响应结构在增量/全量两种模式下恒定
            entities.put("changes", new ArrayList<JournalRow>());
            return new PullResult(entities, latestCursor(journal, userId));
        }
        // 增量：游标之后、按 id 升序的单页 journal；全局目录事件（0）对所有租户可见。
        List<JournalRow> rows = journal.selectChanges(userId, cursor, limit);
        long max = cursor;
        for (JournalRow row : rows) {
            max = Math.max(max, row.id());
        }
        entities.put("changes", rows);
        return new PullResult(entities, max);
    }

    private long latestCursor(SyncJournalMapper journal, long userId) {
        return journal.selectLatestCursor(userId);
    }

    /** rating 读取（payload 缺省时回落已有值；null 安全）。 */
    private static Double ratingOf(JsonNode payload) {
        return ratingOf(payload, null);
    }

    private static Double ratingOf(JsonNode payload, Double fallback) {
        if (payload == null || !payload.hasNonNull("rating")) {
            return fallback;
        }
        JsonNode node = payload.get("rating");
        return node.isNumber() ? node.asDouble() : fallback;
    }

    private static String str(Object v) {
        return v == null ? null : String.valueOf(v);
    }

    private static long num(Object v, long def) {
        if (v instanceof Number n) {
            return n.longValue();
        }
        if (v instanceof String s) {
            try {
                return Long.parseLong(s.trim());
            } catch (NumberFormatException ignored) {
                return def;
            }
        }
        return def;
    }
}
