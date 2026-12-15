-- V7__docs_trash.sql（OFF-25 回收站；形态对齐 vision V11 照片软删先例，第265轮 OFF P1 批）
-- 软删两列：deleted_at=软删起点（NULL=未删），purge_after=到期清理时点（=deleted_at+保留期）。
-- 保留期默认 30 天（PM Q-OFF-1 客户端30天/服务端待确认 → 任务口径回落 30 天先例；
-- 架构卷4/5 tombstone 60 天数字登记为冲突点待终裁）；配置键 docs.trash.retention-days。
ALTER TABLE docs_document ADD COLUMN deleted_at TIMESTAMP NULL;
ALTER TABLE docs_document ADD COLUMN purge_after TIMESTAMP NULL;
CREATE INDEX idx_docs_document_deleted ON docs_document (deleted_at);
CREATE INDEX idx_docs_document_purge ON docs_document (purge_after);
ALTER TABLE docs_block_doc ADD COLUMN deleted_at TIMESTAMP NULL;
ALTER TABLE docs_block_doc ADD COLUMN purge_after TIMESTAMP NULL;
CREATE INDEX idx_docs_block_doc_deleted ON docs_block_doc (deleted_at);
CREATE INDEX idx_docs_block_doc_purge ON docs_block_doc (purge_after);
