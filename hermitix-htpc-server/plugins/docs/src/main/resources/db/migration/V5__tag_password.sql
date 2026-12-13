-- V5__tag_password.sql（第240轮·§3 密码推广收官）：文档标签空间密码。
ALTER TABLE docs_tag ADD COLUMN password_hash VARCHAR(255) NULL;
CREATE INDEX idx_docs_tag_password ON docs_tag (password_hash);
