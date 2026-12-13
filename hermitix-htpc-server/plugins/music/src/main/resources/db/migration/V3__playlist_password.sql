-- V3__playlist_password.sql（第239轮·§3 密码推广）：歌单空间密码。
-- 同 vision V9/media V11 规则：password_hash 可空=无密码；Argon2id；只写不回显。
ALTER TABLE music_playlist ADD COLUMN password_hash VARCHAR(255) NULL;
CREATE INDEX idx_music_playlist_password ON music_playlist (password_hash);
