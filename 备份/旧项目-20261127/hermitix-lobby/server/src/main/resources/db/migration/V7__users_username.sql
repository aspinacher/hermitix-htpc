-- 用户名作为登录凭据（邮箱仅用于重置密码）
ALTER TABLE users ADD COLUMN username VARCHAR(24) NULL AFTER display_name;
UPDATE users SET username = LOWER(SUBSTRING_INDEX(email, '@', 1)) WHERE username IS NULL;
ALTER TABLE users MODIFY COLUMN username VARCHAR(24) NOT NULL;
ALTER TABLE users ADD UNIQUE INDEX uniq_users_username (username);
ALTER TABLE users ADD COLUMN disabled TINYINT(1) NOT NULL DEFAULT 0;
ALTER TABLE users MODIFY COLUMN email VARCHAR(255) NULL;
