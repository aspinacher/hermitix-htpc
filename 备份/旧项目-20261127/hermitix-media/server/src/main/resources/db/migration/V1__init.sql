CREATE TABLE media_library (
    id          VARCHAR(36)  NOT NULL,
    name        VARCHAR(255) NOT NULL,
    type        VARCHAR(50)  NULL,
    storage_path VARCHAR(500) NULL,
    scan_cron   VARCHAR(64)  NULL,
    created_at  DATETIME     NULL,
    PRIMARY KEY (id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE media_item (
    id          VARCHAR(36)  NOT NULL,
    library_id  VARCHAR(36)  NULL,
    object_key  VARCHAR(500) NOT NULL,
    file_path   VARCHAR(500) NULL,
    file_size   BIGINT       NULL,
    duration    INT          NULL,
    codec_video VARCHAR(32)  NULL,
    codec_audio VARCHAR(32)  NULL,
    width       INT          NULL,
    height      INT          NULL,
    bitrate     INT          NULL,
    hash_md5    VARCHAR(64)  NULL,
    title_raw   VARCHAR(255) NULL,
    created_at  DATETIME     NULL,
    PRIMARY KEY (id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE media_metadata (
    item_id      VARCHAR(36)  NOT NULL,
    tmdb_id      BIGINT       NULL,
    douban_id    VARCHAR(64)  NULL,
    title_cn     VARCHAR(255) NULL,
    title_en     VARCHAR(255) NULL,
    overview     TEXT         NULL,
    poster_url   VARCHAR(500) NULL,
    backdrop_url VARCHAR(500) NULL,
    release_date VARCHAR(32)  NULL,
    rating       DOUBLE       NULL,
    genres       VARCHAR(500) NULL,
    cast_names   VARCHAR(1000) NULL,
    director     VARCHAR(255) NULL,
    country      VARCHAR(64)  NULL,
    runtime      INT          NULL,
    updated_at   DATETIME     NULL,
    PRIMARY KEY (item_id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE category (
    id        VARCHAR(36)  NOT NULL,
    parent_id VARCHAR(36)  NULL,
    name      VARCHAR(128) NOT NULL,
    icon      VARCHAR(128) NULL,
    sort      INT          NULL DEFAULT 0,
    PRIMARY KEY (id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE transcode_task (
    id          VARCHAR(36)  NOT NULL,
    item_id     VARCHAR(36)  NOT NULL,
    profile     VARCHAR(32)  NOT NULL,
    status      VARCHAR(16)  NOT NULL,
    progress    INT          NULL DEFAULT 0,
    output_key  VARCHAR(500) NULL,
    error_msg   VARCHAR(500) NULL,
    created_at  DATETIME     NULL,
    finished_at DATETIME     NULL,
    PRIMARY KEY (id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE playback_record (
    id               VARCHAR(36) NOT NULL,
    user_id          VARCHAR(64) NULL,
    item_id          VARCHAR(36) NOT NULL,
    position_seconds BIGINT      NULL,
    duration_seconds BIGINT      NULL,
    last_played_at   DATETIME    NULL,
    PRIMARY KEY (id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 默认分类，与设计文档中的分类树一致
INSERT INTO category (id, parent_id, name, icon, sort) VALUES
  ('1', NULL, '电影', 'movie', 1),
  ('2', NULL, '电视剧', 'tv', 2),
  ('3', NULL, '动漫', 'anime', 3),
  ('4', NULL, '纪录片', 'documentary', 4);