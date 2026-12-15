-- V7__book_metadata.sql（BOO-02 元数据刮削——契约基线化·数据面半）
-- MySQL8 与 H2（MODE=MySQL）双兼容（同 V6 口径）。
-- book 表新增元数据四列（全部可空、纯增量——旧契约 {id,userId,title,author,format,objectKey,fileSize,createdAt}
-- 消费方不受影响）；isbn/publisher/published_year/summary 经 PUT /api/books/{id}/metadata 手动录入/增强。
-- 在线刮削源不接的裁决依据：需求侧 Q5 无刮削源白名单（仅走服务端 admin scrape、无白名单则占位）+
-- C6 LAN 边界禁外网依赖；EPUB OPF 本地自提取（零外网）见 BookMetadataEndpoints/extract 端点。

ALTER TABLE book ADD COLUMN isbn VARCHAR(32) NULL;
ALTER TABLE book ADD COLUMN publisher VARCHAR(255) NULL;
ALTER TABLE book ADD COLUMN published_year INT NULL;
ALTER TABLE book ADD COLUMN summary VARCHAR(2048) NULL;
