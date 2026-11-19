-- media-plugin 归属列索引（P1-09 定；替代旧 V5__user_auth.sql）
-- 旧 V5 的 sys_user / sys_remember_token 不迁：身份与令牌归 auth-plugin V1（users/sessions/revoked_tokens/
-- remember_tokens/auth_pairs），media 禁自建认证表；业务表经 user_id 归属列挂接 auth 用户体系。
CREATE INDEX idx_media_item_user ON media_item (user_id);
CREATE INDEX idx_media_library_user ON media_library (user_id);
CREATE INDEX idx_transcode_task_user ON transcode_task (user_id);
