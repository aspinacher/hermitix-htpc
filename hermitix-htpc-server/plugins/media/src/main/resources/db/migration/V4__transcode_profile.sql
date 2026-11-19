-- 转码 profile 注册表：客户端可在页面增删改查，"输出参数可配置"落到数据库而非 application.properties。
-- 内置 profile 由本迁移写入（builtin=1）；新增 profile 走 API，不改代码。
-- M-5 修复：内置 8 个 = V4 种子 = 代码默认三处合一（TranscodeTypes.BUILTINS 为唯一代码事实源，
--   旧死代码 TranscodeProfiles.load/defaults 已删除；一致性由 ProfileConsistencyTest 断言）。
CREATE TABLE transcode_profile (
    id            VARCHAR(36)  NOT NULL,
    name          VARCHAR(64)  NOT NULL,
    type          VARCHAR(16)  NOT NULL,
    args          TEXT         NULL,
    container_args TEXT        NULL,
    output_path   VARCHAR(255) NULL,
    variants      VARCHAR(512) NULL,
    builtin       TINYINT      NOT NULL DEFAULT 0,
    created_at    TIMESTAMP    NULL,
    PRIMARY KEY (id)
);
ALTER TABLE transcode_profile ADD CONSTRAINT uk_transcode_profile_name UNIQUE (name);

-- 内置 profile：faststart 秒开、三档 HLS、缩略图
INSERT INTO transcode_profile (id, name, type, args, container_args, output_path, variants, builtin, created_at) VALUES
  ('faststart', 'faststart', 'mp4',
   '-c copy -movflags +faststart', NULL, 'output.mp4', NULL, 1, NOW()),
  ('hls_1080', 'hls_1080', 'hls',
   '-vf scale=-2:1080 -c:v libx264 -b:v 4M -c:a aac -b:a 128k', NULL, 'index.m3u8', NULL, 1, NOW()),
  ('hls_720', 'hls_720', 'hls',
   '-vf scale=-2:720 -c:v libx264 -b:v 2M -c:a aac -b:a 128k', NULL, 'index.m3u8', NULL, 1, NOW()),
  ('hls_480', 'hls_480', 'hls',
   '-vf scale=-2:480 -c:v libx264 -b:v 1M -c:a aac -b:a 96k', NULL, 'index.m3u8', NULL, 1, NOW()),
  ('hls_360', 'hls_360', 'hls',
   '-vf scale=-2:360 -c:v libx264 -b:v 800k -c:a aac -b:a 64k', NULL, 'index.m3u8', NULL, 1, NOW()),
  ('hls_240', 'hls_240', 'hls',
   '-vf scale=-2:240 -c:v libx264 -b:v 400k -c:a aac -b:a 64k', NULL, 'index.m3u8', NULL, 1, NOW()),
  ('thumb', 'thumb', 'frames',
   '-vf select=''not(mod(n,300))'',scale=320:-1 -vsync vfr', NULL, 'frames/%04d.jpg', NULL, 1, NOW()),
  ('adaptive', 'adaptive', 'hls',
   NULL, NULL, 'master.m3u8', 'hls_480,hls_360,hls_240', 1, NOW());
