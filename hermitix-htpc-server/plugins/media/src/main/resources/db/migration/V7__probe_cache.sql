-- 章节/容器元数据探测缓存（Q-P17c-C①）：进程内缓存的**跨进程补充**（重启后仍可复用）。
-- 语义：object_key 为主键；payload 存 ffprobe 解析结果（JSON）；expires_at 为 epoch 毫秒（过期即重探）。
-- 口径：**只缓存成功结果**（探测失败不写库 → 下一轮可重试）。
CREATE TABLE media_probe_cache (
    object_key VARCHAR(500) NOT NULL,
    payload    TEXT         NULL,
    expires_at BIGINT       NULL,
    updated_at TIMESTAMP    NULL,
    PRIMARY KEY (object_key)
);
