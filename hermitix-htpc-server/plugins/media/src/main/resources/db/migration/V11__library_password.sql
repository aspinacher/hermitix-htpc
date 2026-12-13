-- V11__library_password.sql（第239轮·§3 密码推广）：媒体库空间密码。
-- 与 vision V9 同规则：password_hash 可空=无密码；Argon2id（server-api Passwords）；只写不回显。
ALTER TABLE media_library ADD COLUMN password_hash VARCHAR(255) NULL;
CREATE INDEX idx_media_library_password ON media_library (password_hash);
