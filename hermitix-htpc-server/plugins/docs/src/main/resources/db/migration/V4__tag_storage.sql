-- V4__tag_storage.sql（第235轮·批H）：文档标签树节点绑定对象存储配置。
-- storage_profile_id 可空=用 docs 域默认；storage_prefix 可空=默认 tag/<id>/。
ALTER TABLE docs_tag ADD COLUMN storage_profile_id VARCHAR(36) NULL;
ALTER TABLE docs_tag ADD COLUMN storage_prefix VARCHAR(255) NULL;
CREATE INDEX idx_docs_tag_storage ON docs_tag (storage_profile_id);
