-- V4__track_lyrics.sql（第264轮 MUS-15 歌词同步）：曲目歌词表（每曲目一条歌词，唯一键 track_id）。
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL、
-- 无外键约束（属主校验在端点层经 music_track.user_id 推导，与 V1 一致）。
-- 歌词为小文本（应用层 256KiB 上限），content 内联 DB 存储、不依赖对象存储（degraded 模式可用）；
-- format 闭集 lrc/plain；source 闭集 sidecar/upload/manual；offset_ms=用户校准偏移（毫秒，FM-MUS-15 偏移可校准，
-- 同步判定=客户端 position_ms - offset_ms，与客户端 hermitix-music player.rs active_lrc_index 同口径）。
CREATE TABLE music_track_lyric (
    id         VARCHAR(36)  NOT NULL,
    track_id   VARCHAR(36)  NOT NULL,
    format     VARCHAR(16)  NOT NULL,
    content    TEXT         NOT NULL,
    source     VARCHAR(16)  NOT NULL,
    lang       VARCHAR(16)  NULL,
    offset_ms  BIGINT       NOT NULL DEFAULT 0,
    created_at TIMESTAMP    NULL,
    updated_at TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_music_track_lyric ON music_track_lyric (track_id);