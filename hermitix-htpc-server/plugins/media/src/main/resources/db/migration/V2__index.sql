-- media-plugin 索引（来源：旧 V2__index.sql 原样迁入）
CREATE INDEX idx_media_item_object_key ON media_item (object_key);
CREATE INDEX idx_media_item_library_id ON media_item (library_id);
CREATE INDEX idx_media_item_hash ON media_item (hash_md5);
CREATE INDEX idx_category_parent ON category (parent_id);
CREATE INDEX idx_transcode_status ON transcode_task (status);
CREATE INDEX idx_transcode_item ON transcode_task (item_id);
CREATE INDEX idx_playback_user_item ON playback_record (user_id, item_id);
