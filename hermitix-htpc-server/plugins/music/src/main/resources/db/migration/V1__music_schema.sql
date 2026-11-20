-- music-plugin schema（M1，docs/05 主功能扩展方案）
-- MySQL8 与 H2（MODE=MySQL 库内集成自测）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL
-- 目录约定：对象键 <prefix>/<artist>/<album>/<nn-title>.<ext>，扫描解析三级模型

CREATE TABLE music_artist (
    id         VARCHAR(36)  NOT NULL,
    name       VARCHAR(255) NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_music_artist_name ON music_artist (name);

CREATE TABLE music_album (
    id         VARCHAR(36)  NOT NULL,
    artist_id  VARCHAR(36)  NOT NULL,
    name       VARCHAR(255) NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_music_album ON music_album (artist_id, name);

CREATE TABLE music_track (
    id               VARCHAR(36)  NOT NULL,
    album_id         VARCHAR(36)  NULL,
    user_id          VARCHAR(64)  NOT NULL DEFAULT 'local',
    object_key       VARCHAR(500) NOT NULL,
    file_size        BIGINT       NULL,
    title            VARCHAR(255) NULL,
    track_no         INT          NULL,
    format           VARCHAR(16)  NULL,
    duration_seconds INT          NULL,
    created_at       TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_music_track_album ON music_track (album_id);
CREATE UNIQUE INDEX uk_music_track_key ON music_track (object_key);

CREATE TABLE music_favorite (
    id         VARCHAR(36) NOT NULL,
    user_id    VARCHAR(64) NOT NULL,
    track_id   VARCHAR(36) NOT NULL,
    created_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_music_fav ON music_favorite (user_id, track_id);

CREATE TABLE music_playlist (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL,
    name       VARCHAR(255) NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);

CREATE TABLE music_playlist_track (
    id          VARCHAR(36) NOT NULL,
    playlist_id VARCHAR(36) NOT NULL,
    track_id    VARCHAR(36) NOT NULL,
    position    INT         NOT NULL,
    created_at  TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
