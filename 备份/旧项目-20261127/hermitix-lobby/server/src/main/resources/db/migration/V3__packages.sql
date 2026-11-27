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
