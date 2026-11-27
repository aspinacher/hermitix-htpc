-- 管理员角色与注册开关（首个注册用户=管理员）
ALTER TABLE users ADD COLUMN role VARCHAR(16) NOT NULL DEFAULT 'user';
UPDATE users SET role = 'admin' ORDER BY created_at ASC LIMIT 1;

-- 全局设置表（registration_open 等）
CREATE TABLE IF NOT EXISTS app_settings (
    settings_key VARCHAR(64) PRIMARY KEY,
    settings_value VARCHAR(255) NOT NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

INSERT IGNORE INTO app_settings(settings_key, settings_value) VALUES('registration_open', 'true');