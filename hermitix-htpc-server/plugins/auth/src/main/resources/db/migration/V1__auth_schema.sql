-- CP-1 auth-plugin schema（共享 schema hermitix_server，01 §7 分层）
-- MySQL8 与 H2（库内集成自测）双兼容：AUTO_INCREMENT / TIMESTAMP DEFAULT CURRENT_TIMESTAMP / 显式约束名
-- 依赖：无（auth 为身份底座，仅外键本 schema 内自引用）

CREATE TABLE users (
    id BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    username VARCHAR(64) NOT NULL UNIQUE,
    email VARCHAR(255),
    display_name VARCHAR(128),
    status VARCHAR(16) NOT NULL DEFAULT 'enabled',
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE user_credentials (
    user_id BIGINT NOT NULL PRIMARY KEY,
    algo VARCHAR(16) NOT NULL,
    password_hash VARCHAR(255) NOT NULL,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT fk_auth_credential_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

CREATE TABLE roles (
    name VARCHAR(64) NOT NULL PRIMARY KEY,
    description VARCHAR(255)
);

CREATE TABLE permissions (
    name VARCHAR(128) NOT NULL PRIMARY KEY,
    description VARCHAR(255)
);

CREATE TABLE role_permissions (
    role_name VARCHAR(64) NOT NULL,
    permission_name VARCHAR(128) NOT NULL,
    PRIMARY KEY (role_name, permission_name),
    CONSTRAINT fk_auth_role_perm_role FOREIGN KEY (role_name) REFERENCES roles (name) ON DELETE CASCADE,
    CONSTRAINT fk_auth_role_perm_perm FOREIGN KEY (permission_name) REFERENCES permissions (name) ON DELETE CASCADE
);

CREATE TABLE user_roles (
    user_id BIGINT NOT NULL,
    role_name VARCHAR(64) NOT NULL,
    PRIMARY KEY (user_id, role_name),
    CONSTRAINT fk_auth_user_role_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT fk_auth_user_role_role FOREIGN KEY (role_name) REFERENCES roles (name) ON DELETE CASCADE
);

-- sessions：refresh 令牌封装（单次轮换）+ 当前 access jti（登出/改密全吊销写入 revoked_tokens）
CREATE TABLE sessions (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    device VARCHAR(128) NOT NULL DEFAULT 'unknown',
    access_jti VARCHAR(64),
    refresh_jti VARCHAR(64),
    refresh_hash VARCHAR(64) NOT NULL,
    expires_at TIMESTAMP NOT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    revoked_at TIMESTAMP NULL
);
CREATE INDEX idx_auth_sessions_user ON sessions (user_id);

-- revoked_tokens：JWT 撤销表（修 media「token 不写库无法吊销」与 lobby「JWT 无吊销」两个 S1 缺陷；P2 迁 cache 插件）
CREATE TABLE revoked_tokens (
    jti VARCHAR(64) NOT NULL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    expires_at TIMESTAMP NOT NULL
);
CREATE INDEX idx_auth_revoked_user ON revoked_tokens (user_id);

-- auth_pairs：扫码配对（FP-C12，hermitix://pair/{id}/expires_in=60）
CREATE TABLE auth_pairs (
    id VARCHAR(64) NOT NULL PRIMARY KEY,
    status VARCHAR(16) NOT NULL DEFAULT 'pending',
    bound_user_id BIGINT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    expires_at TIMESTAMP NOT NULL,
    bound_at TIMESTAMP NULL,
    access_token VARCHAR(1024) NULL,
    refresh_token VARCHAR(64) NULL
);

-- remember_tokens：selector:validator 双要素（FP-C13，30 天滑动）
CREATE TABLE remember_tokens (
    selector VARCHAR(64) NOT NULL PRIMARY KEY,
    validator_hash VARCHAR(64) NOT NULL,
    user_id BIGINT NOT NULL,
    expires_at TIMESTAMP NOT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX idx_auth_remember_user ON remember_tokens (user_id);

-- RBAC 种子：角色 + 权限点 + 授予（权限点规范 <plugin>:<resource>:<action>）
INSERT INTO roles (name, description) VALUES ('admin', '管理员');
INSERT INTO roles (name, description) VALUES ('user', '普通用户');
INSERT INTO permissions (name, description) VALUES ('auth:user:manage', '用户管理：角色/禁用/重置密码');
INSERT INTO permissions (name, description) VALUES ('auth:session:manage', '会话管理：查看/吊销会话');
INSERT INTO role_permissions (role_name, permission_name) VALUES ('admin', 'auth:user:manage');
INSERT INTO role_permissions (role_name, permission_name) VALUES ('admin', 'auth:session:manage');
