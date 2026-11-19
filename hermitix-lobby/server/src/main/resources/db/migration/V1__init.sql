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
    updated_at DATETIME(6) NOT NULL,
    INDEX idx_sync_cursor (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
