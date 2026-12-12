-- V9（第 191 轮·视觉打磨收尾）：本地抽取海报对象键（TMDB poster_url 之外的兜底海报）。
-- PosterService 首次请求时 ffmpeg 抽帧上传，键缓存于此列；NULL=未抽取。
ALTER TABLE media_metadata ADD COLUMN poster_key VARCHAR(500) NULL;