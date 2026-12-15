-- V7__play_history.sql（COM-11 续播卡 music 域数据面；对齐 media playback_record 形态）：用户级播放记录表。
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL、
-- 无外键约束（可见性校验在端点层经 music_track.user_id 推导，与 V1/music_favorite、V5/music_track_rating 一致）。
-- 用户级播放记录：(user_id, track_id) 唯一键 = upsert 去重（同用户同曲目重复上报只更新 last_played_at，
-- 对齐 media uk_playback_user_item 与 music_favorite uk_music_fav 先例）；last_played_at = 续播卡时间序排序键
-- （GET /api/music/playback/history ORDER BY last_played_at DESC，media PlaybackMapper.history 同口径）。
-- position_seconds/duration_seconds 对齐 media 播放位置上报形态（秒，可空；music 当前前端于播放发起时上报，二者通常为空）。
-- 曲目删除时随行清理（MusicEndpoints.deleteTrack 级联，防孤儿行；music_track 为 inner join 端亦自然隐藏孤儿行）。
CREATE TABLE music_play_history (
    id               VARCHAR(36) NOT NULL,
    user_id          VARCHAR(64) NOT NULL,
    track_id         VARCHAR(36) NOT NULL,
    position_seconds BIGINT      NULL,
    duration_seconds BIGINT      NULL,
    last_played_at   TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_music_play_history ON music_play_history (user_id, track_id);