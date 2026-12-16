-- V6__learn_course_taxonomy.sql（LRN-01 课程库浏览：分类/标签/难度字段 + 组合筛选支撑；实施批 2026-12-17）
-- 版本号纪律（分册1 §2.2 / V5 尾注）：learn 插件实有 V1-V5 → 顺延 V6；history 表 = flyway_schema_history_learn_plugin。
-- MySQL8 + H2（MODE=MySQL）双兼容（V4/V5 同口径）：ALTER TABLE ADD COLUMN 可空无默认（存量行 NULL，
-- 旧客户端/旧数据零迁移成本）；tags 用 TEXT 承载 JSON 数组文档（options_json/answer_json 同款 H2 实证形态，
-- CLOB 别名，MyBatis 映射 String——Question 模型先例）。
-- 设计口径（LRN-01 设计自定）：category=自由字符串（≤64，端点层校验长度）；tags=自由标签列表（JSON 数组，
-- 端点层校验数组形态/去空/限量）；difficulty=枚举 beginner/intermediate/advanced（与全库英文枚举一致，
-- 端点层 422 校验）。列表过滤在端点层内存过滤（与既有 q/status 同模式：候选集=owner∪member 小表）；
-- category/difficulty 索引按 V5 惯例补（owner/status 同款），为后续 SQL 下推预留。

ALTER TABLE learn_course ADD COLUMN category VARCHAR(64);
ALTER TABLE learn_course ADD COLUMN tags TEXT;
ALTER TABLE learn_course ADD COLUMN difficulty VARCHAR(16);

CREATE INDEX idx_learn_course_category ON learn_course (category, deleted_at);
CREATE INDEX idx_learn_course_difficulty ON learn_course (difficulty, deleted_at);
