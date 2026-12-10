-- ㊱轮（Q-P17d）：**位置型书签**本地表（原型 P7「书签」Tab：01:22:08 · 沙虫初现 + 在播放器内添加书签）。
--
-- 口径（原型 media.detail + 1318 行实现锚点）：
-- - 本表 = **用户手动位置书签**（与 media_marks 的**片头片尾跳过点**不是同一实体）；
-- - **纯本地**（服务端无对应端点/专表；原型明写「本地存储形态待补」→ 本表先落本地形态）；
-- - 同一媒体**多条**书签（按位置升序）；标题可空（未命名 → 展示「用户书签」）。
CREATE TABLE IF NOT EXISTS media_bookmarks (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    media_id      TEXT    NOT NULL,
    position_secs INTEGER NOT NULL,
    title         TEXT,
    created_at    TEXT    NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_media_bookmarks_media
    ON media_bookmarks(media_id, position_secs);
