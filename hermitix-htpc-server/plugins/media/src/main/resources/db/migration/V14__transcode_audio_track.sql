-- V14__transcode_audio_track.sql（媒体域声道切换·路径A：转码派生单音轨产物）
-- transcode_task 记录「音轨派生」任务所用的源音轨序号（-map 0:a:<n> 的 n）；NULL=普通转码（既有行为不变）。
-- 版本号说明：V13 已被并行批 media-subtitle-lyrics 占用（V13__subtitle_pref.sql），本批顺延 V14（2026-12-17 协调）。
-- MySQL8 与 H2（MODE=MySQL）双兼容：ALTER TABLE ... ADD COLUMN 双方言同语法；可空列、无默认值、无索引。
ALTER TABLE transcode_task ADD COLUMN audio_track_index INT NULL;
