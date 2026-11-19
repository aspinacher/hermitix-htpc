package com.bb_docs.hermitix.lobby.model;

/** journal 追加的可变载体（record 无 setter 不能用 useGeneratedKeys，CP-3 教训）。 */
public final class JournalEntry {

    private long id;
    private long userId;
    private String entity;
    private String entityId;
    private String op;
    private long version;
    private String payload;

    public static JournalEntry of(long userId, String entity, String entityId, String op, long version, String payload) {
        JournalEntry entry = new JournalEntry();
        entry.userId = userId;
        entry.entity = entity;
        entry.entityId = entityId;
        entry.op = op;
        entry.version = version;
        entry.payload = payload == null || payload.isBlank() ? "{}" : payload;
        return entry;
    }

    public long getId() {
        return id;
    }

    public void setId(long id) {
        this.id = id;
    }

    public long getUserId() {
        return userId;
    }

    public String getEntity() {
        return entity;
    }

    public String getEntityId() {
        return entityId;
    }

    public String getOp() {
        return op;
    }

    public long getVersion() {
        return version;
    }

    public String getPayload() {
        return payload;
    }
}
