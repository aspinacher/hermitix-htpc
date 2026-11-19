-- 用户认证表：用户名密码登录 + Remember Me
CREATE TABLE sys_user (
    id            VARCHAR(36)  NOT NULL,
    username      VARCHAR(64)  NOT NULL,
    password_hash VARCHAR(128) NOT NULL COMMENT 'BCrypt 哈希',
    email         VARCHAR(128) NULL,
    created_at    DATETIME     NULL,
    updated_at    DATETIME     NULL,
    PRIMARY KEY (id),
    UNIQUE KEY uk_user_username (username),
    UNIQUE KEY uk_user_email (email)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- Remember Me Token：长效登录凭证（默认 30 天）
CREATE TABLE sys_remember_token (
    id           VARCHAR(36)  NOT NULL,
    user_id      VARCHAR(36)  NOT NULL,
    selector     VARCHAR(24)  NOT NULL COMMENT '查找用',
    validator    VARCHAR(64)  NOT NULL COMMENT 'BCrypt 哈希验证器',
    expires_at   DATETIME     NOT NULL,
    created_at   DATETIME     NULL,
    PRIMARY KEY (id),
    UNIQUE KEY uk_remember_selector (selector),
    KEY idx_remember_user (user_id),
    KEY idx_remember_expires (expires_at)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;