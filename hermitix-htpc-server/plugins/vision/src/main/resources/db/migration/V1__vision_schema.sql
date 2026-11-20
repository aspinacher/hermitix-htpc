-- vision-plugin schema（M2，docs/05 主功能扩展方案）
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL
-- 时间线：按 taken_at（EXIF DateTimeOriginal，回退上传时间）分组

CREATE TABLE vision_photo (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL DEFAULT 'local',
    object_key VARCHAR(500) NOT NULL,
    file_size  BIGINT       NULL,
    width      INT          NULL,
    height     INT          NULL,
    format     VARCHAR(16)  NULL,
    taken_at   TIMESTAMP    NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_vision_photo_key ON vision_photo (object_key);
CREATE INDEX idx_vision_photo_taken ON vision_photo (taken_at);

CREATE TABLE vision_album (
    id         VARCHAR(36)  NOT NULL,
    user_id    VARCHAR(64)  NOT NULL,
    name       VARCHAR(255) NOT NULL,
    created_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);

CREATE TABLE vision_album_photo (
    id         VARCHAR(36) NOT NULL,
    album_id   VARCHAR(36) NOT NULL,
    photo_id   VARCHAR(36) NOT NULL,
    created_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_vision_album_photo ON vision_album_photo (album_id, photo_id);
