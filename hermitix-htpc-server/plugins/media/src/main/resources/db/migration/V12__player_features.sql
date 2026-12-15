-- V12__player_features.sql（播放器侧功能点：MED-05 收藏 / MED-13 字幕 / MED-14 音轨 / MED-25 跳片头片尾）
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、BOOLEAN 双方言可跑、
-- TIMESTAMP NULL（应用层或 CURRENT_TIMESTAMP 写入）、无外键约束（归属校验在端点层，与 V1 一致）。
-- 实测（H2 2.3.232 MODE=MySQL）：INSERT ... ON DUPLICATE KEY UPDATE 与 BOOLEAN DEFAULT FALSE 均可用。

-- MED-05 收藏（用户×条目；与 music-plugin music_favorite 同构）
CREATE TABLE media_favorite (
    id         VARCHAR(36) NOT NULL,
    user_id    VARCHAR(64) NOT NULL,
    item_id    VARCHAR(36) NOT NULL,
    created_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_media_favorite ON media_favorite (user_id, item_id);
CREATE INDEX idx_media_favorite_item ON media_favorite (item_id);

-- MED-13 字幕（外挂上传 .srt/.vtt/.ass；embedded=true 为容器内嵌软字幕提取登记，source_track_index 记录来源轨）
CREATE TABLE media_subtitle (
    id                 VARCHAR(36)  NOT NULL,
    item_id            VARCHAR(36)  NOT NULL,
    user_id            VARCHAR(64)  NOT NULL DEFAULT 'local',
    object_key         VARCHAR(500) NOT NULL,
    format             VARCHAR(8)   NOT NULL,
    label              VARCHAR(128) NULL,
    lang               VARCHAR(16)  NULL,
    embedded           BOOLEAN      NOT NULL DEFAULT FALSE,
    source_track_index INT          NULL,
    created_at         TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_media_subtitle_item ON media_subtitle (item_id);

-- MED-14 音轨（多音轨条目登记/清单；Web 端多音轨播放=转码派生 -map 0:a:N 或客户端选轨，本表为数据面）
CREATE TABLE media_audio_track (
    id          VARCHAR(36)  NOT NULL,
    item_id     VARCHAR(36)  NOT NULL,
    track_index INT          NULL,
    codec       VARCHAR(32)  NULL,
    language    VARCHAR(16)  NULL,
    label       VARCHAR(128) NULL,
    channels    INT          NULL,
    is_default  BOOLEAN      NOT NULL DEFAULT FALSE,
    source      VARCHAR(16)  NOT NULL DEFAULT 'manual',
    created_at  TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE INDEX idx_media_audio_track_item ON media_audio_track (item_id);

-- MED-14 音轨选择（用户级偏好；track_id 引用 media_audio_track.id，主键=user×条目）
CREATE TABLE media_audio_pref (
    user_id    VARCHAR(64) NOT NULL,
    item_id    VARCHAR(36) NOT NULL,
    track_id   VARCHAR(36) NOT NULL,
    updated_at TIMESTAMP   NULL,
    PRIMARY KEY (user_id, item_id)
);

-- MED-25 跳片头片尾（条目级标记，单位秒；「跳过」判定由客户端用播放进度+本标记计算，服务端只存标记）
CREATE TABLE media_skip_mark (
    item_id     VARCHAR(36) NOT NULL,
    intro_start INT         NULL,
    intro_end   INT         NULL,
    outro_start INT         NULL,
    outro_end   INT         NULL,
    updated_at  TIMESTAMP   NULL,
    PRIMARY KEY (item_id)
);