-- V5__track_rating.sql（MUS-04 曲目评分，P1/P2 小项批）：用户级曲目评分表。
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL、
-- 无外键约束（可见性校验在端点层经 music_track.user_id 推导，与 V1/music_favorite 一致）。
-- 评分为用户级（契约盘点卷3 T-MUS-05：「评分不跨 Profile 同步为当前接受口径」；03 数据模型卷4C：
-- rating 0~5 客户端本地兜底列的服务端对偶承载）：独立表而非 music_track 加列——评分属评分者、
-- 曲目属库对象；music_favorite (user_id, track_id) 唯一键同先例。rating 闭集 1~5（0=未评分，不落行，
-- 清除=删行）；端点层校验（BAD_REQUEST 400），无 DB CHECK（对齐 V1 惯例）。
CREATE TABLE music_track_rating (
    id         VARCHAR(36) NOT NULL,
    user_id    VARCHAR(64) NOT NULL,
    track_id   VARCHAR(36) NOT NULL,
    rating     INT         NOT NULL,
    created_at TIMESTAMP   NULL,
    updated_at TIMESTAMP   NULL,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_music_track_rating ON music_track_rating (user_id, track_id);
