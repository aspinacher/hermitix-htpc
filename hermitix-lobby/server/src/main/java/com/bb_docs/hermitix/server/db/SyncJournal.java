package com.bb_docs.hermitix.server.db;

import java.util.Map;

/// sync_journal：服务端游标日志（id 自增即游标）。
public final class SyncJournal {
    private SyncJournal() {}

    public static long append(String userId, String entity, String entityId, String op, long version, String payloadJson) {
        return Db.inTx(s -> {
            Q.exec(s, "INSERT INTO sync_journal(entity, entity_id, op, version, payload, updated_at) VALUES(?, ?, ?, ?, CAST(? AS JSON), NOW(6))",
                    entity, entityId, op, version, payloadJson == null || payloadJson.isBlank() ? "{}" : payloadJson);
            Map<String, Object> row = Q.one(s, "SELECT LAST_INSERT_ID() AS lid");
            return ((Number) row.get("lid")).longValue();
        });
    }
}
