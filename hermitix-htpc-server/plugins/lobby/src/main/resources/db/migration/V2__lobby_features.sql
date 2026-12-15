-- ===== V2__lobby_features.sql =====
-- 游戏域功能点（2026-12-15 契约第一节）：games 资产字段 / user_game_state /
-- packages.template_id 绑定 / devices 设备注册 / rooms 房间。
-- 平台兼容（对齐 V1 头注释约束）：不用 ENGINE/CHARSET/ON UPDATE 等 MySQL 专有语法；
-- BOOLEAN 双方言可跑（MySQL=TINYINT(1) 别名）；列名全小写下划线；表名带 hermitix_lobby. 前缀。

-- games 资产字段（B7/B10）
ALTER TABLE hermitix_lobby.games ADD COLUMN system_name VARCHAR(64) NULL;
ALTER TABLE hermitix_lobby.games ADD COLUMN source VARCHAR(16) NOT NULL DEFAULT 'manual';
ALTER TABLE hermitix_lobby.games ADD COLUMN steam_appid VARCHAR(32) NULL;
ALTER TABLE hermitix_lobby.games ADD COLUMN rom_object_key VARCHAR(512) NULL;
ALTER TABLE hermitix_lobby.games ADD COLUMN rom_sha256 VARCHAR(64) NULL;
ALTER TABLE hermitix_lobby.games ADD COLUMN rom_size BIGINT NULL;
ALTER TABLE hermitix_lobby.games ADD COLUMN rom_format VARCHAR(16) NULL;
CREATE INDEX idx_lobby_games_steam ON hermitix_lobby.games(steam_appid);

-- 每用户游戏状态（B7/B8；全局游戏不共享状态，状态归用户）
CREATE TABLE hermitix_lobby.user_game_state (
    user_id BIGINT NOT NULL,
    game_id VARCHAR(36) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'unplayed',
    play_seconds BIGINT NOT NULL DEFAULT 0,
    last_played_at DATETIME(6) NULL,
    version BIGINT NOT NULL DEFAULT 1,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (user_id, game_id)
);

-- 模板↔安装包绑定（A8）
ALTER TABLE hermitix_lobby.packages ADD COLUMN template_id VARCHAR(64) NULL;
CREATE INDEX idx_lobby_pkg_template ON hermitix_lobby.packages(template_id);

-- 设备注册（A7/A9，替代 /api/devices 空壳）
CREATE TABLE hermitix_lobby.devices (
    id VARCHAR(64) NOT NULL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    name VARCHAR(128) NOT NULL,
    os VARCHAR(32) NULL,
    arch VARCHAR(16) NULL,
    cached_cores VARCHAR(4000) NULL,
    last_seen_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
CREATE INDEX idx_lobby_devices_user ON hermitix_lobby.devices(user_id);

-- 房间（C1）
CREATE TABLE hermitix_lobby.rooms (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    code VARCHAR(6) NOT NULL,
    host_id BIGINT NOT NULL,
    guest_id BIGINT NULL,
    system_name VARCHAR(64) NULL,
    game_id VARCHAR(36) NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'waiting',
    host_ready BOOLEAN NOT NULL DEFAULT FALSE,
    guest_ready BOOLEAN NOT NULL DEFAULT FALSE,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    last_heartbeat_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
CREATE UNIQUE INDEX uq_lobby_room_code ON hermitix_lobby.rooms(code);
CREATE INDEX idx_lobby_room_host ON hermitix_lobby.rooms(host_id);
CREATE INDEX idx_lobby_room_guest ON hermitix_lobby.rooms(guest_id);

