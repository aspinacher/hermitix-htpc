package com.bb_docs.hermitix.lobby.service;

import com.bb_docs.hermitix.lobby.mapper.GameMapper;
import com.bb_docs.hermitix.lobby.model.GameRow;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * 管理端游戏目录（全局目录 user_id IS NULL + 批量导入）。
 * <p>全局目录与用户条目同表，以 user_id 区分：NULL = 管理员维护的全局目录，数字 = 用户自建。
 */
public final class LobbyCatalogService {

    private final DataAccess data;

    public LobbyCatalogService(DataAccess data) {
        this.data = data;
    }

    public List<GameRow> adminGames(String like, int limit) {
        return data.mapper(GameMapper.class).selectAdminList(like, limit);
    }

    public GameRow createGame(Map<String, Object> body) {
        GameRow row = new GameRow(
                str(body.get("id")) != null ? str(body.get("id")) : UUID.randomUUID().toString(),
                null,
                str(body.get("title")) == null ? "" : str(body.get("title")),
                str(body.get("normalized_title")) == null ? "" : str(body.get("normalized_title")),
                str(body.get("summary")),
                str(body.get("release_date")),
                str(body.get("cover_url")),
                body.get("rating") instanceof Number n ? n.doubleValue() : null,
                1L,
                false,
                Instant.now());
        data.mapper(GameMapper.class).insertGlobal(row);
        return row;
    }

    public Map<String, Object> updateGame(String id, Map<String, Object> body) {
        GameMapper mapper = data.mapper(GameMapper.class);
        GameRow existing = mapper.selectGlobalById(id);
        if (existing == null) {
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("status", "not_found");
            out.put("id", id);
            return out;
        }
        GameRow row = new GameRow(id, null,
                body.get("title") != null ? str(body.get("title")) : existing.title(),
                body.get("normalized_title") != null ? str(body.get("normalized_title")) : existing.normalizedTitle(),
                body.get("summary") != null ? str(body.get("summary")) : existing.summary(),
                body.get("release_date") != null ? str(body.get("release_date")) : existing.releaseDate(),
                body.get("cover_url") != null ? str(body.get("cover_url")) : existing.coverUrl(),
                body.get("rating") instanceof Number n ? n.doubleValue() : existing.rating(),
                existing.version() + 1, existing.deleted(), Instant.now());
        mapper.updateGlobal(id, row.title(), row.normalizedTitle(), row.summary(), row.releaseDate(),
                row.coverUrl(), row.rating());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("status", "updated");
        out.put("id", id);
        return out;
    }

    /** 批量导入（items 数组）：逐条创建，返回成功/失败计数。 */
    public Map<String, Object> batchGames(Map<String, Object> body) {
        List<?> items = body.get("items") instanceof List<?> list ? list : List.of();
        int ok = 0;
        List<String> errors = new ArrayList<>();
        for (Object item : items) {
            if (item instanceof Map<?, ?> map) {
                Map<String, Object> typed = new LinkedHashMap<>();
                map.forEach((k, v) -> typed.put(String.valueOf(k), v));
                try {
                    createGame(typed);
                    ok++;
                } catch (RuntimeException failure) {
                    errors.add(String.valueOf(failure.getMessage()));
                }
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("total", items.size());
        out.put("imported", ok);
        out.put("failed", errors.size());
        out.put("errors", errors);
        return out;
    }

    /** 管理端用户列表（跨 schema 读 hermitix_server.users + user_roles；身份数据单一归属 auth，此处只读展示）。 */
    public List<Map<String, Object>> adminUsers() {
        List<Map<String, Object>> out = new ArrayList<>();
        for (com.bb_docs.hermitix.lobby.model.AuthUserRow row
                : data.mapper(com.bb_docs.hermitix.lobby.mapper.AuthUserMapper.class).selectAll()) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", row.id());
            m.put("username", row.username());
            m.put("email", row.email());
            m.put("displayName", row.displayName());
            m.put("status", row.status());
            m.put("role", row.role());
            out.add(m);
        }
        return out;
    }

    private static String str(Object v) {
        return v == null ? null : String.valueOf(v);
    }
}
