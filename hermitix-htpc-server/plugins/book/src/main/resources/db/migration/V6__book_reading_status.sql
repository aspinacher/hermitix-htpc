-- V6__book_reading_status.sql（BOO-24 阅读统计与想读清单——阅读状态半；T-BOO-04 planned 想读清单 3 端点族服务端实现）
-- MySQL8 与 H2（MODE=MySQL）双兼容：单语句 ALTER、无 IF NOT EXISTS（Flyway 保证一次性执行；
-- MySQL 8 不支持 ADD COLUMN IF NOT EXISTS），写法对齐 V1~V5 通例。
-- read_status=阅读状态闭集 want|reading|finished（端点层校验，DB 不加 CHECK——与 V1~V5 无 CHECK 风格一致）；
-- NULL=未标记。想读清单=read_status='want' 的书集合（不另建表——客户端 book_wants 表为本列的投影镜像，
-- 见 03-数据模型-卷4D；服务端单一事实源在 book 表，多设备共享经 book-plugin 契约面）。

ALTER TABLE book ADD COLUMN read_status VARCHAR(16) NULL;
CREATE INDEX idx_book_user_status ON book (user_id, read_status);
