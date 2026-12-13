-- V3__deck_password.sql（第240轮·§3 密码推广收官）：学习卡组空间密码。
ALTER TABLE learn_deck ADD COLUMN password_hash VARCHAR(255) NULL;
CREATE INDEX idx_learn_deck_password ON learn_deck (password_hash);
