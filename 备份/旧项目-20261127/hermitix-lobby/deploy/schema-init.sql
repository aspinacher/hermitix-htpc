-- hermitix-lobby 全量 schema（V1-V5 合并，Flyway 移除后新部署初始化用）

-- ===== V1__init.sql =====
SET NAMES utf8mb4;

CREATE TABLE users (
    id CHAR(36) PRIMARY KEY,
    email VARCHAR(255) NOT NULL UNIQUE,
    password_hash VARCHAR(255) NOT NULL,
    display_name VARCHAR(128) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE devices (
    id CHAR(36) PRIMARY KEY,
    user_id CHAR(36) NOT NULL,
    name VARCHAR(128) NOT NULL,
    platform VARCHAR(32) NOT NULL,
    revoked TINYINT(1) NOT NULL DEFAULT 0,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    last_seen_at DATETIME(6) NULL,
    CONSTRAINT fk_devices_user FOREIGN KEY (user_id) REFERENCES users(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE refresh_tokens (
    id CHAR(36) PRIMARY KEY,
    user_id CHAR(36) NOT NULL,
    device_id CHAR(36) NOT NULL,
    token_hash VARCHAR(255) NOT NULL UNIQUE,
    expires_at DATETIME(6) NOT NULL,
    revoked TINYINT(1) NOT NULL DEFAULT 0,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT fk_tokens_user FOREIGN KEY (user_id) REFERENCES users(id),
    CONSTRAINT fk_tokens_device FOREIGN KEY (device_id) REFERENCES devices(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE games (
    id CHAR(36) PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    normalized_title VARCHAR(255) NOT NULL,
    summary TEXT NULL,
    release_date DATE NULL,
    cover_url VARCHAR(512) NULL,
    rating FLOAT NULL,
    version BIGINT NOT NULL DEFAULT 1,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE INDEX idx_games_normalized ON games(normalized_title);
CREATE FULLTEXT INDEX idx_games_ft ON games(normalized_title) WITH PARSER ngram;

CREATE TABLE game_identities (
    id CHAR(36) PRIMARY KEY,
    game_id CHAR(36) NOT NULL,
    source_type VARCHAR(64) NOT NULL,
    external_id VARCHAR(255) NOT NULL,
    confidence FLOAT NULL,
    version BIGINT NOT NULL DEFAULT 1,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
    UNIQUE KEY uq_identity (source_type, external_id),
    CONSTRAINT fk_identities_game FOREIGN KEY (game_id) REFERENCES games(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE library_sources (
    id CHAR(36) PRIMARY KEY,
    device_id CHAR(36) NOT NULL,
    kind VARCHAR(32) NOT NULL,
    display_name VARCHAR(255) NOT NULL,
    config JSON NOT NULL,
    last_scan_at DATETIME(6) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE library_items (
    id CHAR(36) PRIMARY KEY,
    source_id CHAR(36) NOT NULL,
    game_id CHAR(36) NULL,
    external_id VARCHAR(255) NOT NULL,
    title VARCHAR(255) NOT NULL,
    installed TINYINT(1) NULL,
    last_seen_at DATETIME(6) NULL,
    version BIGINT NOT NULL DEFAULT 1,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
    UNIQUE KEY uq_item (source_id, external_id),
    CONSTRAINT fk_items_source FOREIGN KEY (source_id) REFERENCES library_sources(id),
    CONSTRAINT fk_items_game FOREIGN KEY (game_id) REFERENCES games(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE INDEX idx_items_external ON library_items(external_id);

CREATE TABLE favorites (
    id CHAR(36) PRIMARY KEY,
    user_id CHAR(36) NOT NULL,
    game_id CHAR(36) NOT NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    UNIQUE KEY uq_favorite (user_id, game_id),
    CONSTRAINT fk_fav_user FOREIGN KEY (user_id) REFERENCES users(id),
    CONSTRAINT fk_fav_game FOREIGN KEY (game_id) REFERENCES games(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE tags (
    id CHAR(36) PRIMARY KEY,
    user_id CHAR(36) NOT NULL,
    name VARCHAR(64) NOT NULL,
    color VARCHAR(16) NULL,
    version BIGINT NOT NULL DEFAULT 1,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
    CONSTRAINT fk_tags_user FOREIGN KEY (user_id) REFERENCES users(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE game_tags (
    game_id CHAR(36) NOT NULL,
    tag_id CHAR(36) NOT NULL,
    PRIMARY KEY (game_id, tag_id),
    CONSTRAINT fk_gt_game FOREIGN KEY (game_id) REFERENCES games(id),
    CONSTRAINT fk_gt_tag FOREIGN KEY (tag_id) REFERENCES tags(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE play_sessions (
    id CHAR(36) PRIMARY KEY,
    user_id CHAR(36) NULL,
    item_id CHAR(36) NULL,
    device_id CHAR(36) NOT NULL,
    started_at DATETIME(6) NOT NULL,
    ended_at DATETIME(6) NULL,
    duration_secs BIGINT NOT NULL DEFAULT 0,
    version BIGINT NOT NULL DEFAULT 1,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE emulator_profile_templates (
    id CHAR(36) PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    system_name VARCHAR(64) NOT NULL,
    scope VARCHAR(32) NOT NULL,
    os VARCHAR(32) NOT NULL,
    args_template TEXT NOT NULL,
    rom_extensions VARCHAR(255) NOT NULL DEFAULT '',
    launch_mode VARCHAR(32) NOT NULL DEFAULT 'direct',
    version BIGINT NOT NULL DEFAULT 1,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE metadata_cache (
    cache_key VARCHAR(255) PRIMARY KEY,
    source VARCHAR(64) NOT NULL,
    payload JSON NOT NULL,
    etag VARCHAR(255) NULL,
    fetched_at DATETIME(6) NOT NULL,
    expires_at DATETIME(6) NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE packages (
    id CHAR(36) PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    kind VARCHAR(32) NOT NULL,
    license VARCHAR(128) NOT NULL,
    publisher VARCHAR(128) NULL,
    homepage VARCHAR(512) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE package_releases (
    id CHAR(36) PRIMARY KEY,
    package_id CHAR(36) NOT NULL,
    version VARCHAR(64) NOT NULL,
    channel VARCHAR(16) NOT NULL DEFAULT 'stable',
    os VARCHAR(32) NOT NULL,
    arch VARCHAR(16) NOT NULL,
    format VARCHAR(16) NOT NULL,
    sha256 CHAR(64) NOT NULL,
    size BIGINT NOT NULL,
    url VARCHAR(512) NOT NULL,
    min_app_version VARCHAR(32) NULL,
    published_at DATETIME(6) NOT NULL,
    UNIQUE KEY uq_release (package_id, os, arch, version, channel),
    CONSTRAINT fk_releases_package FOREIGN KEY (package_id) REFERENCES packages(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE artifacts (
    id CHAR(36) PRIMARY KEY,
    release_id CHAR(36) NOT NULL,
    object_key VARCHAR(512) NOT NULL,
    size BIGINT NOT NULL,
    sha256 CHAR(64) NOT NULL,
    CONSTRAINT fk_artifacts_release FOREIGN KEY (release_id) REFERENCES package_releases(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE repo_sources (
    id CHAR(36) PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    kind VARCHAR(16) NOT NULL DEFAULT 'private',
    base_url VARCHAR(512) NOT NULL,
    auth_token_ref VARCHAR(128) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE sync_journal (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    entity VARCHAR(64) NOT NULL,
    entity_id CHAR(36) NOT NULL,
    op VARCHAR(16) NOT NULL,
    version BIGINT NOT NULL,
    payload JSON NULL,
    updated_at DATETIME(6) NOT NULL,
    INDEX idx_sync_cursor (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- ===== V2__sync_columns.sql =====
-- 同步闭环所需：软删、版本、租户列（ADR-009）
ALTER TABLE games ADD COLUMN user_id CHAR(36) NULL, ADD COLUMN deleted TINYINT(1) NOT NULL DEFAULT 0;
CREATE INDEX idx_games_user ON games(user_id);
ALTER TABLE game_identities ADD COLUMN deleted TINYINT(1) NOT NULL DEFAULT 0;
ALTER TABLE favorites ADD COLUMN version BIGINT NOT NULL DEFAULT 1, ADD COLUMN deleted TINYINT(1) NOT NULL DEFAULT 0, ADD COLUMN updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6);
ALTER TABLE tags ADD COLUMN deleted TINYINT(1) NOT NULL DEFAULT 0;
ALTER TABLE play_sessions ADD COLUMN deleted TINYINT(1) NOT NULL DEFAULT 0;
ALTER TABLE emulator_profile_templates ADD COLUMN user_id CHAR(36) NULL, ADD COLUMN deleted TINYINT(1) NOT NULL DEFAULT 0;

-- ===== V3__packages.sql =====
-- Package Registry 表（T-E7-01）
CREATE TABLE IF NOT EXISTS packages (
    id CHAR(36) PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    kind VARCHAR(32) NOT NULL,
    license VARCHAR(128) NOT NULL,
    publisher VARCHAR(128) NULL,
    homepage VARCHAR(512) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS package_releases (
    id CHAR(36) PRIMARY KEY,
    package_id CHAR(36) NOT NULL,
    version VARCHAR(64) NOT NULL,
    channel VARCHAR(16) NOT NULL DEFAULT 'stable',
    os VARCHAR(32) NOT NULL,
    arch VARCHAR(16) NOT NULL,
    format VARCHAR(16) NOT NULL,
    sha256 CHAR(64) NOT NULL,
    size BIGINT NOT NULL,
    url VARCHAR(512) NOT NULL,
    min_app_version VARCHAR(32) NULL,
    published_at DATETIME(6) NOT NULL,
    UNIQUE KEY uq_release (package_id, os, arch, version, channel),
    CONSTRAINT fk_releases_package FOREIGN KEY (package_id) REFERENCES packages(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS artifacts (
    id CHAR(36) PRIMARY KEY,
    release_id CHAR(36) NOT NULL,
    object_key VARCHAR(512) NOT NULL,
    size BIGINT NOT NULL,
    sha256 CHAR(64) NOT NULL,
    CONSTRAINT fk_artifacts_release FOREIGN KEY (release_id) REFERENCES package_releases(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS repo_sources (
    id CHAR(36) PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    kind VARCHAR(16) NOT NULL DEFAULT 'private',
    base_url VARCHAR(512) NOT NULL,
    auth_token_ref VARCHAR(128) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- ===== V4__admin_and_discovery.sql =====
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
-- ===== V5__emulator_registry.sql =====
-- 模拟器注册表（服务端为数据源）：客户端按 OS/arch 拉取自己平台的集成定义
ALTER TABLE emulator_profile_templates ADD COLUMN arch VARCHAR(16) NOT NULL DEFAULT 'x64';
ALTER TABLE emulator_profile_templates ADD COLUMN backend VARCHAR(32) NOT NULL DEFAULT 'standalone';
ALTER TABLE emulator_profile_templates ADD COLUMN exe_hints TEXT NULL COMMENT 'JSON 数组：本平台常见安装路径提示';
ALTER TABLE emulator_profile_templates ADD COLUMN core_ext VARCHAR(16) NULL COMMENT '核心扩展名 .dll/.so/.dylib';

-- 全局种子：RetroArch 三平台（NES/SNES/GBA/街机等经 libretro core）
INSERT IGNORE INTO emulator_profile_templates(id, user_id, name, system_name, scope, os, arch, backend, args_template, rom_extensions, launch_mode, exe_hints, core_ext) VALUES
('tpl-ra-win', NULL, 'RetroArch', '多系统', 'global', 'windows', 'x64', 'retroarch',
 '-L {core} {rom}', 'zip;nes;fds;sfc;smc;gb;gbc;gba;md;n64;z64', 'retroarch',
 '["C:/Program Files/RetroArch/retroarch.exe", "C:/Program Files (x86)/RetroArch/retroarch.exe", "D:/Emulators/RetroArch/retroarch.exe"]', '.dll'),
('tpl-ra-linux', NULL, 'RetroArch', '多系统', 'global', 'linux', 'x64', 'retroarch',
 '-L {core} {rom}', 'zip;nes;fds;sfc;smc;gb;gbc;gba;md;n64;z64', 'retroarch',
 '["/usr/bin/retroarch", "/usr/local/bin/retroarch", "/snap/bin/retroarch"]', '.so'),
('tpl-ra-mac', NULL, 'RetroArch', '多系统', 'global', 'macos', 'arm64', 'retroarch',
 '-L {core} {rom}', 'zip;nes;fds;sfc;smc;gb;gbc;gba;md', 'retroarch',
 '["/Applications/RetroArch.app/Contents/MacOS/RetroArch"]', '.dylib'),

-- 独立模拟器（各平台安装形态不同）
('tpl-mesen-win', NULL, 'Mesen', 'NES/GB/SMS', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'nes;fds;gb;gbc;sms;gg', 'standalone',
 '["C:/Program Files/Mesen/Mesen.exe", "D:/Emulators/Mesen/Mesen.exe"]', NULL),
('tpl-mame-win', NULL, 'MAME', '街机', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'zip;7z', 'standalone',
 '["C:/mame/mame.exe", "D:/Emulators/mame/mame.exe"]', NULL),
('tpl-mame-linux', NULL, 'MAME', '街机', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'zip;7z', 'standalone',
 '["/usr/games/mame", "/usr/bin/mame"]', NULL),
('tpl-pcsx2-win', NULL, 'PCSX2', 'PS2', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'iso;cue;chd', 'standalone',
 '["C:/Program Files/PCSX2/pcsx2.exe", "D:/Emulators/PCSX2/pcsx2.exe"]', NULL),
('tpl-dolphin-win', NULL, 'Dolphin', 'Wii/GC', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'iso;rvz;wbfs', 'standalone',
 '["C:/Program Files/Dolphin-x64/Dolphin.exe", "D:/Emulators/Dolphin/Dolphin.exe"]', NULL),
('tpl-dolphin-mac', NULL, 'Dolphin', 'Wii/GC', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'iso;rvz;wbfs', 'standalone',
 '["/Applications/Dolphin.app/Contents/MacOS/Dolphin"]', NULL);

-- ===== V7 users_username =====
ALTER TABLE users ADD COLUMN username VARCHAR(24) NULL AFTER display_name;
UPDATE users SET username = LOWER(SUBSTRING_INDEX(email, '@', 1)) WHERE username IS NULL;
ALTER TABLE users MODIFY COLUMN username VARCHAR(24) NOT NULL;
ALTER TABLE users ADD UNIQUE INDEX uniq_users_username (username);
ALTER TABLE users ADD COLUMN disabled TINYINT(1) NOT NULL DEFAULT 0;
ALTER TABLE users MODIFY COLUMN email VARCHAR(255) NULL;

-- ===== V8__journal_payload.sql =====
-- T4 标签多端同步：journal payload 列（存量缺陷修复：增量 pull 带回 upsert 内容）
ALTER TABLE sync_journal ADD COLUMN payload JSON NULL;

-- ===== V9__catalog_sync.sql =====
-- 目录中心批次（C1a）：模拟器档案 user-scope 同步实体（P7）+ game_tags 关联同步列（P5）
CREATE TABLE IF NOT EXISTS emulator_profiles (
    id CHAR(36) PRIMARY KEY,
    user_id CHAR(36) NOT NULL,
    name VARCHAR(128) NOT NULL,
    system_name VARCHAR(64) NOT NULL,
    os VARCHAR(32) NOT NULL,
    arch VARCHAR(16) NOT NULL DEFAULT 'x64',
    executable_path VARCHAR(512) NULL,
    args_template TEXT NULL,
    rom_extensions VARCHAR(255) NULL,
    launch_mode VARCHAR(32) NOT NULL DEFAULT 'direct',
    version BIGINT NOT NULL DEFAULT 1,
    deleted TINYINT(1) NOT NULL DEFAULT 0,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
    INDEX idx_emu_profiles_user (user_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- game_tags 升级为同步实体：版本/软删列（实体键仍为 (game_id, tag_id)，租户经 tags.user_id 传导）
ALTER TABLE game_tags
    ADD COLUMN version BIGINT NOT NULL DEFAULT 1,
    ADD COLUMN deleted TINYINT(1) NOT NULL DEFAULT 0,
    ADD COLUMN updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6);

-- ===== V10__emulator_registry_expand.sql =====
-- 目录中心 C4a（P7）：模板注册表扩充——Playnite 内置检测清单对标，三平台 exe_hints。
-- 与 V5 同构（INSERT IGNORE 幂等）；Dolphin 补 linux，PCSX2 补 linux/mac，其余为 P7 新增清单。
INSERT IGNORE INTO emulator_profile_templates(id, user_id, name, system_name, scope, os, arch, backend, args_template, rom_extensions, launch_mode, exe_hints, core_ext) VALUES
('tpl-dolphin-linux', NULL, 'Dolphin', 'Wii/GC', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'iso;rvz;wbfs', 'standalone',
 '["/usr/bin/dolphin-emu", "/usr/local/bin/dolphin-emu", "/snap/bin/dolphin-emu"]', NULL),
('tpl-pcsx2-linux', NULL, 'PCSX2', 'PS2', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'iso;cue;chd', 'standalone',
 '["/usr/bin/pcsx2", "/snap/bin/pcsx2", "/app/bin/pcsx2"]', NULL),
('tpl-pcsx2-mac', NULL, 'PCSX2', 'PS2', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'iso;cue;chd', 'standalone',
 '["/Applications/PCSX2.app/Contents/MacOS/PCSX2"]', NULL),
('tpl-rpcs3-win', NULL, 'RPCS3', 'PS3', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'iso;pkg;elf', 'standalone',
 '["C:/Program Files/RPCS3/rpcs3.exe", "D:/Emulators/RPCS3/rpcs3.exe"]', NULL),
('tpl-rpcs3-linux', NULL, 'RPCS3', 'PS3', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'iso;pkg;elf', 'standalone',
 '["/usr/bin/rpcs3", "/app/bin/rpcs3"]', NULL),
('tpl-rpcs3-mac', NULL, 'RPCS3', 'PS3', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'iso;pkg;elf', 'standalone',
 '["/Applications/RPCS3.app/Contents/MacOS/RPCS3"]', NULL),
('tpl-ryujinx-win', NULL, 'Ryujinx', 'Switch', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'nsp;xci', 'standalone',
 '["C:/Program Files/Ryujinx/Ryujinx.exe", "D:/Emulators/Ryujinx/Ryujinx.Ava.exe"]', NULL),
('tpl-ryujinx-linux', NULL, 'Ryujinx', 'Switch', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'nsp;xci', 'standalone',
 '["/usr/bin/ryujinx", "/opt/Ryujinx/Ryujinx"]', NULL),
('tpl-ppsspp-win', NULL, 'PPSSPP', 'PSP', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'iso;cso;pbp', 'standalone',
 '["C:/Program Files/PPSSPP/PPSSPPWindows64.exe", "D:/Emulators/PPSSPP/PPSSPPWindows64.exe"]', NULL),
('tpl-ppsspp-linux', NULL, 'PPSSPP', 'PSP', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'iso;cso;pbp', 'standalone',
 '["/usr/bin/PPSSPPSDL", "/snap/bin/ppsspp"]', NULL),
('tpl-ppsspp-mac', NULL, 'PPSSPP', 'PSP', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'iso;cso;pbp', 'standalone',
 '["/Applications/PPSSPP.app/Contents/MacOS/PPSSPP"]', NULL),
('tpl-mgba-win', NULL, 'mGBA', 'GBA', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'gba;zip', 'standalone',
 '["C:/Program Files/mGBA/mGBA.exe", "D:/Emulators/mGBA/mGBA.exe"]', NULL),
('tpl-mgba-linux', NULL, 'mGBA', 'GBA', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'gba;zip', 'standalone',
 '["/usr/bin/mgba", "/usr/bin/mgba-qt"]', NULL),
('tpl-mgba-mac', NULL, 'mGBA', 'GBA', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'gba;zip', 'standalone',
 '["/Applications/mGBA.app/Contents/MacOS/mGBA"]', NULL),
('tpl-melonds-win', NULL, 'MelonDS', 'NDS', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'nds;dsi;zip', 'standalone',
 '["C:/Program Files/melonDS/melonDS.exe", "D:/Emulators/melonDS/melonDS.exe"]', NULL),
('tpl-melonds-linux', NULL, 'MelonDS', 'NDS', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'nds;dsi;zip', 'standalone',
 '["/usr/bin/melonDS"]', NULL),
('tpl-duckstation-win', NULL, 'DuckStation', 'PS1', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'chd;cue;bin;iso;pbp', 'standalone',
 '["C:/Program Files/DuckStation/duckstation-qt-x64-ReleaseLTCG.exe", "D:/Emulators/DuckStation/duckstation-qt-x64-ReleaseLTCG.exe"]', NULL),
('tpl-duckstation-linux', NULL, 'DuckStation', 'PS1', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'chd;cue;bin;iso;pbp', 'standalone',
 '["/usr/bin/duckstation-qt", "/app/bin/duckstation-qt"]', NULL),
('tpl-duckstation-mac', NULL, 'DuckStation', 'PS1', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'chd;cue;bin;iso;pbp', 'standalone',
 '["/Applications/DuckStation.app/Contents/MacOS/DuckStation"]', NULL),
('tpl-redream-win', NULL, 'redream', 'Dreamcast', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'gdi;cdi;chd', 'standalone',
 '["C:/Program Files/redream/redream.exe", "D:/Emulators/redream/redream.exe"]', NULL),
('tpl-redream-linux', NULL, 'redream', 'Dreamcast', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'gdi;cdi;chd', 'standalone',
 '["/usr/bin/redream"]', NULL),
('tpl-xemu-win', NULL, 'xemu', 'Xbox', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'iso', 'standalone',
 '["C:/Program Files/xemu/xemu.exe", "D:/Emulators/xemu/xemu.exe"]', NULL),
('tpl-xemu-linux', NULL, 'xemu', 'Xbox', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'iso', 'standalone',
 '["/usr/bin/xemu", "/app/bin/xemu"]', NULL),
('tpl-xemu-mac', NULL, 'xemu', 'Xbox', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'iso', 'standalone',
 '["/Applications/xemu.app/Contents/MacOS/xemu"]', NULL),
('tpl-dosboxx-win', NULL, 'DOSBox-X', 'DOS', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'exe;conf;zip', 'standalone',
 '["C:/Program Files/dosbox-x/dosbox-x.exe", "D:/Emulators/DOSBox-X/dosbox-x.exe"]', NULL),
('tpl-dosboxx-linux', NULL, 'DOSBox-X', 'DOS', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'exe;conf;zip', 'standalone',
 '["/usr/bin/dosbox-x", "/app/bin/dosbox-x"]', NULL),
('tpl-dosboxx-mac', NULL, 'DOSBox-X', 'DOS', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'exe;conf;zip', 'standalone',
 '["/Applications/dosbox-x.app/Contents/MacOS/dosbox-x"]', NULL),
('tpl-scummvm-win', NULL, 'ScummVM', 'Scumm', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'scumm', 'standalone',
 '["C:/Program Files/ScummVM/scummvm.exe", "D:/Emulators/ScummVM/scummvm.exe"]', NULL),
('tpl-scummvm-linux', NULL, 'ScummVM', 'Scumm', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'scumm', 'standalone',
 '["/usr/bin/scummvm", "/snap/bin/scummvm"]', NULL),
('tpl-scummvm-mac', NULL, 'ScummVM', 'Scumm', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'scumm', 'standalone',
 '["/Applications/ScummVM.app/Contents/MacOS/ScummVM"]', NULL),
('tpl-cemu-win', NULL, 'Cemu', 'WiiU', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'wux;wud;rpx', 'standalone',
 '["C:/Program Files/Cemu/Cemu.exe", "D:/Emulators/Cemu/Cemu.exe"]', NULL),
('tpl-vita3k-win', NULL, 'Vita3K', 'PSVita', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'vpk', 'standalone',
 '["C:/Program Files/Vita3K/Vita3K.exe", "D:/Emulators/Vita3K/Vita3K.exe"]', NULL),
('tpl-vita3k-linux', NULL, 'Vita3K', 'PSVita', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'vpk', 'standalone',
 '["/usr/bin/Vita3K", "/app/bin/Vita3K"]', NULL),
('tpl-vita3k-mac', NULL, 'Vita3K', 'PSVita', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'vpk', 'standalone',
 '["/Applications/Vita3K.app/Contents/MacOS/Vita3K"]', NULL),
('tpl-ares-win', NULL, 'Ares', '多系统', 'global', 'windows', 'x64', 'standalone',
 '{rom}', 'zip;nes;sfc;gb;n64', 'standalone',
 '["C:/Program Files/ares/ares.exe", "D:/Emulators/ares/ares.exe"]', NULL),
('tpl-ares-linux', NULL, 'Ares', '多系统', 'global', 'linux', 'x64', 'standalone',
 '{rom}', 'zip;nes;sfc;gb;n64', 'standalone',
 '["/usr/bin/ares", "/app/bin/ares"]', NULL),
('tpl-ares-mac', NULL, 'Ares', '多系统', 'global', 'macos', 'arm64', 'standalone',
 '{rom}', 'zip;nes;sfc;gb;n64', 'standalone',
 '["/Applications/ares.app/Contents/MacOS/ares"]', NULL);

