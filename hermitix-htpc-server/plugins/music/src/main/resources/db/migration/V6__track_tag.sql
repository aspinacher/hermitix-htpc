-- V6__track_tag.sql（MUS-04 曲目标签，契约盘点卷3 T-MUS-05 planned 承载：POST/DELETE /api/music/tracks/{id}/tags）。
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL、
-- 无外键约束（可见性校验在端点层经 music_track.user_id 推导，与 V1/music_favorite、V5/music_track_rating 一致）。
-- 标签为用户级自由命名标注（对齐 music_favorite/music_track_rating per-user 模型与「评分不跨 Profile 同步」口径；
-- 不取 games 域 tags/game_tags 双表族——那是 hermitix_lobby 同步协议驱动（version/deleted 列，04 C2 同步桶），
-- music 无标签同步义务，单表硬删即对齐 V1~V5 域惯例）。tag 名 VARCHAR(64) 对齐 vision_tag.name/lobby tags.name 口径；
-- (user_id, track_id, tag) 唯一键=幂等去重（重复 POST 不落新行）；端点层校验（BAD_REQUEST 400），无 DB CHECK（对齐 V1 惯例）。
CREATE TABLE music_track_tag (
    id         VARCHAR(36) NOT NULL,
    user_id    VARCHAR(64) NOT NULL,
    track_id   VARCHAR(36) NOT NULL,
    tag        VARCHAR(64) NOT NULL,
    created_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_music_track_tag ON music_track_tag (user_id, track_id, tag);
