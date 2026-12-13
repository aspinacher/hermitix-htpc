-- V9__album_password.sql（第238轮·§3 空间密码，相册首发）：
-- password_hash 可空=无密码；password_enabled 冗余布尔便于查询（hash 空即 false）。
-- 哈希为 Argon2id（server-api Passwords）；API 只写不回显（与 §9 存储密钥同规则）。
ALTER TABLE vision_album ADD COLUMN password_hash VARCHAR(255) NULL;
CREATE INDEX idx_vision_album_password ON vision_album (password_hash);
