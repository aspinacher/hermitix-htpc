-- V8__track_lyric_multi_lang.sql（媒体域批·歌词 1:N 多版本切换）：music_track_lyric 唯一键
-- (track_id) → (track_id, lang)——一曲目多歌词版本（原文/译文可共存；lang=NULL=原文，
-- lang=BCP-47 标签=译文版本）。存量行 lang 原样保留（NULL=原文），不重写数据。
-- MySQL8 与 H2（MODE=MySQL）双兼容：ALTER TABLE ... DROP INDEX 双方言可跑
-- （media V6__drop_redundant_indexes__mysql 同模式，MediaMigrationTest 守护）。
-- 注意：双方言唯一索引对 NULL lang 均允许多行（NULL≠NULL）——原文版唯一性由端点层
-- upsert 保证（先按 (track_id, NULL) 查原文行再更新，不插第二条）。
ALTER TABLE music_track_lyric DROP INDEX uk_music_track_lyric;
CREATE UNIQUE INDEX uk_music_track_lyric ON music_track_lyric (track_id, lang);
