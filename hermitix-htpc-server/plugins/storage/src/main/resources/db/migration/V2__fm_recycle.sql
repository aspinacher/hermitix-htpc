-- V2__fm_recycle.sql (FM P1 batch): recycle-bin registry for the file management domain.
-- Q-FM-3: registry soft delete + delayed purge. Soft delete moves the object to a tombstone
-- under .fm-trash/<id>/<key>; purge_after = deleted_at + 30 days (RETENTION_DAYS, FM doc SC-05).
-- Rows are kept after restore/purge as the audit trail (never hard-deleted by this plugin).
CREATE TABLE fm_recycle (
    id            VARCHAR(36)   NOT NULL,
    profile_id    VARCHAR(36)   NOT NULL,
    bucket        VARCHAR(255)  NOT NULL,
    object_key    VARCHAR(1024) NOT NULL,
    trash_key     VARCHAR(1024) NOT NULL,
    size_bytes    BIGINT        NOT NULL DEFAULT 0,
    content_type  VARCHAR(255)  NULL,
    etag          VARCHAR(255)  NULL,
    deleted_by    VARCHAR(64)   NULL,
    deleted_at    TIMESTAMP     NOT NULL,
    purge_after   TIMESTAMP     NULL,
    restored_at   TIMESTAMP     NULL,
    restored_key  VARCHAR(1024) NULL,
    purged_at     TIMESTAMP     NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_fm_recycle_scope ON fm_recycle (profile_id, bucket, deleted_at);
CREATE INDEX idx_fm_recycle_expired ON fm_recycle (purge_after, restored_at, purged_at);
