-- ===== V1__lobby_schema.sql =====
-- P1-05~08 lobby-plugin 初始 schema（schema hermitix_lobby，01 §7 分区）
-- 来源：hermitix-lobby deploy/schema-init.sql（V1-V10 合并版，旧库权威）按 04 §3 逐项映射：
--   迁入：games/favorites/tags/game_tags/emulator_profile_templates(+种子)/emulator_profiles/
--         metadata_cache/app_settings/sync_journal/packages/package_releases
--   不迁：users/devices/refresh_tokens（归 auth-plugin 会话/设备体系）、
--         library_sources/library_items/game_identities/artifacts/repo_sources/play_sessions（死表，无代码引用）
-- 平台兼容（MySQL8 + H2 单脚本双跑，对齐 auth V1 教训）：
--   - 表名带 hermitix_lobby. 前缀（共享 DataSource 默认 catalog 是 hermitix_server，必须限定）
--   - BOOLEAN（MySQL=TINYINT(1) 别名）替代裸 TINYINT(1)
--   - 不用 ENGINE/CHARSET、FULLTEXT（ngram）、ON UPDATE CURRENT_TIMESTAMP、ON DUPLICATE KEY 等 MySQL 专有语法
--   - VARCHAR 定长列替代 TEXT（H2 无 TEXT；总行宽控制在 MySQL utf8mb4 65535 字节内）
-- 偏差备案（04 §4/§5）：
--   - user_id 类型 CHAR(36)→BIGINT：与 auth-plugin users.id 对齐（跨 schema 外键 MySQL 不支持，故仅索引不断裂）
--   - sync_journal.user_id NOT NULL DEFAULT 0（L-4 修复）：0=全局目录事件（所有租户 pull 可见），>0=租户私有事件；
--     可空过渡方案否决理由：push 全程 Bearer 鉴权（Principal.userId 必达），新 schema 无存量行；
--     存量库搬迁时按 devices/sessions→users 回填 user_id，回填不了的只能置 0（会放大可见性，须 DBA 核对）
--   - favorites 去掉 uq_favorite(user_id, game_id)：同步实体墓碑语义（软删后重新收藏同游戏不能撞唯一键）
--   - sync_journal.entity_id CHAR(36)→VARCHAR(64)：game_tags 复合键 gid:tid 超 36 字符
--   - game_tags 服务端单调 version 策略保留（客户端 LWW 偏离已在 04 §5 备案）
CREATE SCHEMA IF NOT EXISTS hermitix_lobby;

CREATE TABLE hermitix_lobby.games (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    user_id BIGINT NULL,
    title VARCHAR(255) NOT NULL,
    normalized_title VARCHAR(255) NOT NULL,
    summary VARCHAR(4000) NULL,
    release_date DATE NULL,
    cover_url VARCHAR(512) NULL,
    rating DOUBLE NULL,
    version BIGINT NOT NULL DEFAULT 1,
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
CREATE INDEX idx_games_user ON hermitix_lobby.games(user_id);
CREATE INDEX idx_games_normalized ON hermitix_lobby.games(normalized_title);

CREATE TABLE hermitix_lobby.favorites (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    game_id VARCHAR(36) NOT NULL,
    version BIGINT NOT NULL DEFAULT 1,
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
CREATE INDEX idx_favorites_user ON hermitix_lobby.favorites(user_id);

CREATE TABLE hermitix_lobby.tags (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    name VARCHAR(64) NOT NULL,
    color VARCHAR(16) NULL,
    version BIGINT NOT NULL DEFAULT 1,
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
CREATE INDEX idx_tags_user ON hermitix_lobby.tags(user_id);

-- game_tags：实体键 (game_id, tag_id) 无独立 id；租户语义经 tags.user_id 传导（04 §5）
CREATE TABLE hermitix_lobby.game_tags (
    game_id VARCHAR(36) NOT NULL,
    tag_id VARCHAR(36) NOT NULL,
    version BIGINT NOT NULL DEFAULT 1,
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (game_id, tag_id),
    CONSTRAINT fk_lobby_gt_game FOREIGN KEY (game_id) REFERENCES hermitix_lobby.games(id),
    CONSTRAINT fk_lobby_gt_tag FOREIGN KEY (tag_id) REFERENCES hermitix_lobby.tags(id)
);
CREATE INDEX idx_game_tags_tag ON hermitix_lobby.game_tags(tag_id);

-- emulator_profiles：列以 schema-init 为准（arch/user_id/system_name，04 §5 客户端对齐方向）
CREATE TABLE hermitix_lobby.emulator_profiles (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    name VARCHAR(128) NOT NULL,
    system_name VARCHAR(64) NOT NULL,
    os VARCHAR(32) NOT NULL,
    arch VARCHAR(16) NOT NULL DEFAULT 'x64',
    executable_path VARCHAR(512) NULL,
    args_template VARCHAR(2000) NULL,
    rom_extensions VARCHAR(255) NULL,
    launch_mode VARCHAR(32) NOT NULL DEFAULT 'direct',
    version BIGINT NOT NULL DEFAULT 1,
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
CREATE INDEX idx_emu_profiles_user ON hermitix_lobby.emulator_profiles(user_id);

-- emulator_profile_templates：模拟器注册表（服务端为数据源；user_id 恒 NULL 的 global scope）
CREATE TABLE hermitix_lobby.emulator_profile_templates (
    id VARCHAR(64) NOT NULL PRIMARY KEY,
    user_id BIGINT NULL,
    name VARCHAR(128) NOT NULL,
    system_name VARCHAR(64) NOT NULL,
    scope VARCHAR(32) NOT NULL DEFAULT 'global',
    os VARCHAR(32) NOT NULL,
    arch VARCHAR(16) NOT NULL DEFAULT 'x64',
    backend VARCHAR(32) NOT NULL DEFAULT 'standalone',
    args_template VARCHAR(2000) NOT NULL,
    rom_extensions VARCHAR(255) NOT NULL DEFAULT '',
    launch_mode VARCHAR(32) NOT NULL DEFAULT 'direct',
    exe_hints VARCHAR(4000) NULL,
    core_ext VARCHAR(16) NULL,
    version BIGINT NOT NULL DEFAULT 1,
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);

CREATE TABLE hermitix_lobby.metadata_cache (
    cache_key VARCHAR(255) NOT NULL PRIMARY KEY,
    source VARCHAR(64) NOT NULL,
    payload JSON NOT NULL,
    etag VARCHAR(255) NULL,
    fetched_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    expires_at DATETIME(6) NULL
);

CREATE TABLE hermitix_lobby.app_settings (
    settings_key VARCHAR(64) NOT NULL PRIMARY KEY,
    settings_value VARCHAR(255) NOT NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
INSERT INTO hermitix_lobby.app_settings(settings_key, settings_value) VALUES('registration_open', 'true');

CREATE TABLE hermitix_lobby.sync_journal (
    id BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id BIGINT NOT NULL DEFAULT 0,
    entity VARCHAR(64) NOT NULL,
    entity_id VARCHAR(64) NOT NULL,
    op VARCHAR(16) NOT NULL,
    version BIGINT NOT NULL,
    payload JSON NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);
CREATE INDEX idx_sync_user_cursor ON hermitix_lobby.sync_journal(user_id, id);

CREATE TABLE hermitix_lobby.packages (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    name VARCHAR(128) NOT NULL,
    kind VARCHAR(32) NOT NULL,
    license VARCHAR(128) NOT NULL,
    publisher VARCHAR(128) NULL,
    homepage VARCHAR(512) NULL,
    created_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
);

CREATE TABLE hermitix_lobby.package_releases (
    id VARCHAR(36) NOT NULL PRIMARY KEY,
    package_id VARCHAR(36) NOT NULL,
    version VARCHAR(64) NOT NULL,
    channel VARCHAR(16) NOT NULL DEFAULT 'stable',
    os VARCHAR(32) NOT NULL,
    arch VARCHAR(16) NOT NULL,
    format VARCHAR(16) NOT NULL,
    sha256 VARCHAR(64) NOT NULL,
    size BIGINT NOT NULL,
    url VARCHAR(512) NOT NULL,
    min_app_version VARCHAR(32) NULL,
    published_at DATETIME(6) NOT NULL,
    CONSTRAINT uq_lobby_release UNIQUE (package_id, os, arch, version, channel),
    CONSTRAINT fk_lobby_releases_package FOREIGN KEY (package_id) REFERENCES hermitix_lobby.packages(id)
);

-- 模板种子：从 deploy/schema-init.sql V5__emulator_registry + V10__emulator_registry_expand 原样迁入（~40 条）
INSERT INTO hermitix_lobby.emulator_profile_templates(id, user_id, name, system_name, scope, os, arch, backend, args_template, rom_extensions, launch_mode, exe_hints, core_ext) VALUES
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
INSERT INTO hermitix_lobby.emulator_profile_templates(id, user_id, name, system_name, scope, os, arch, backend, args_template, rom_extensions, launch_mode, exe_hints, core_ext) VALUES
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

