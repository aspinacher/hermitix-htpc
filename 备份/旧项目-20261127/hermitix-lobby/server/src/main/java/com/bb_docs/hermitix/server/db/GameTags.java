package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// game_tags 关联同步实体（P5，目录中心批次）。
/// 实体键为 (game_id, tag_id)，无独立 id 列；租户语义经 tags.user_id 传导。
/// 版本策略：服务端单调自增（每次应用 +1、应用即复活 deleted=0）——本地表无版本列，
/// 且「删后重关联」要求后写必胜，客户端版本 LWW 在此实体上不适用（与规格的偏离已记录于执行计划报告）。
public final class GameTags {
    private GameTags() {}

    public record Row(String gameId, String tagId, long version, boolean deleted, String updatedAt) {}

    /// 归属校验：tag 必须属于该用户（防串写），game 必须已存在（同时满足 FK）。
    private static boolean writable(String userId, String gameId, String tagId) {
        return Db.inTx(s -> {
            Map<String, Object> tag = Q.one(s, "SELECT user_id FROM tags WHERE id = ?", tagId);
            if (tag == null || !userId.equals(String.valueOf(tag.get("user_id")))) return false;
            Map<String, Object> game = Q.one(s, "SELECT id FROM games WHERE id = ?", gameId);
            return game != null;
        });
    }

    private static long applyOne(String userId, String gameId, String tagId, boolean delete) {
        if (!writable(userId, gameId, tagId)) return 0L;
        return Db.inTx(s -> {
            Map<String, Object> cur = Q.one(s,
                "SELECT version FROM game_tags WHERE game_id = ? AND tag_id = ?", gameId, tagId);
            if (cur == null) {
                // 墓碑落库：保证快照可向新设备传播删除
                Q.exec(s, "INSERT INTO game_tags(game_id, tag_id, version, deleted, updated_at) VALUES(?, ?, 1, ?, CURRENT_TIMESTAMP(6))",
                        gameId, tagId, delete ? 1 : 0);
                return 1L;
            }
            long v = ((Number) cur.getOrDefault("version", 1L)).longValue() + 1;
            Q.exec(s, "UPDATE game_tags SET deleted = ?, version = ?, updated_at = CURRENT_TIMESTAMP(6) WHERE game_id = ? AND tag_id = ?",
                    delete ? 1 : 0, v, gameId, tagId);
            return v;
        });
    }

    /// 关联 upsert（新增/复活）。返回服务端新版本；0 = 归属或存在性校验未过（按冲突丢弃）。
    public static long upsert(String userId, String gameId, String tagId) {
        return applyOne(userId, gameId, tagId, false);
    }

    /// 软删（墓碑）。返回服务端新版本；0 = 校验未过。
    public static long softDelete(String userId, String gameId, String tagId) {
        return applyOne(userId, gameId, tagId, true);
    }
}
