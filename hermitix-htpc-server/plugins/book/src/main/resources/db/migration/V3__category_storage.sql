-- V3__category_storage.sql（第235轮·批H）：书籍分类绑定对象存储配置。
-- storage_profile_id 可空=用 book 域默认；storage_prefix 可空=默认 category/<id>/。
ALTER TABLE book_category ADD COLUMN storage_profile_id VARCHAR(36) NULL;
ALTER TABLE book_category ADD COLUMN storage_prefix VARCHAR(255) NULL;
CREATE INDEX idx_book_category_storage ON book_category (storage_profile_id);
