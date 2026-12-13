-- V4__category_password.sql（第240轮·§3 密码推广收官）：书籍分类空间密码。
-- 同 vision/media/music 规则：password_hash 可空=无密码；Argon2id；只写不回显。
ALTER TABLE book_category ADD COLUMN password_hash VARCHAR(255) NULL;
CREATE INDEX idx_book_category_password ON book_category (password_hash);
