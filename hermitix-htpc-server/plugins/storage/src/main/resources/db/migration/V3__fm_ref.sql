-- V3__fm_ref.sql (storage-domain batch, FM-19): cross-domain reference registry (file_ref locator model).
-- Frozen model: FM doc model-vol2 section FM-4.2 file_ref draft; SC-FM-07 = locator only, never copy content.
-- Dual-DB compatible (MySQL8 production + H2 MODE=MySQL tests): unique index width
-- (64+500+16+64) * 4B = 2576B < InnoDB 3072B limit; object_key VARCHAR(500) aligned with the
-- media/music/vision/book/docs house convention. bucket VARCHAR(64) = S3 spec cap (63 chars + margin).
-- ref_domain whitelist (SC-FM-07): media/vision/music/book/learn; ref_role: source/output/derived (FM doc 8.2).
CREATE TABLE fm_ref (
    id             VARCHAR(36)   NOT NULL,
    profile_id     VARCHAR(36)   NOT NULL,
    bucket         VARCHAR(64)   NOT NULL,
    object_key     VARCHAR(500)  NOT NULL,
    ref_domain     VARCHAR(16)   NOT NULL,
    ref_entity_id  VARCHAR(64)   NOT NULL,
    ref_role       VARCHAR(16)   NOT NULL DEFAULT 'source',
    created_by     VARCHAR(64)   NULL,
    created_at     TIMESTAMP     NOT NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_fm_ref_locator ON fm_ref (bucket, object_key, ref_domain, ref_entity_id);
CREATE INDEX idx_fm_ref_entity ON fm_ref (ref_domain, ref_entity_id);
