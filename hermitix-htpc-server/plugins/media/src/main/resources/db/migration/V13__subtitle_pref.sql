-- V13__subtitle_pref.sql（媒体域批·字幕用户偏好）：仿 V12 media_audio_pref 同构——
-- 用户×条目 → 默认字幕（media_subtitle.id）；主键 (user_id, item_id) 一人一条。
-- 悬挂引用（字幕被删）由端点层诚实置 null（同 media_audio_pref 口径，见 MediaAudioEndpoints.resolveSelected）。
-- MySQL8 与 H2（MODE=MySQL）双兼容：无 ENGINE/CHARSET 子句、VARCHAR(36) 主键、TIMESTAMP NULL、无外键约束。
CREATE TABLE media_subtitle_pref (
    user_id     VARCHAR(64) NOT NULL,
    item_id     VARCHAR(36) NOT NULL,
    subtitle_id VARCHAR(36) NOT NULL,
    updated_at  TIMESTAMP   NULL,
    PRIMARY KEY (user_id, item_id)
);
