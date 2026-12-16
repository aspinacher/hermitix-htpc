-- V1__parental_schema.sql（COM-12 家长控制 · B1 数据模型批：五表全集；终稿 = docs/方案文档/系统架构/
-- COM-12家长控制设计-2026-12-16-分册1 §2.3，用户已批准敏感决策推荐提案①~④；lead 任务书 2026-12-16：设计是蓝图）。
-- 双库口径（notification V1/learn V5 头注同款）：CREATE TABLE + 独立 CREATE INDEX（auth V1/storage V2/media V1 同式，均有 H2 通过实证）；
-- 不带 schema 前缀（audit 的 hermitix_server. 前缀无 H2 背书，不采）；无 ENGINE/CHARSET 子句、无外键（归属校验全在端点层，learn V5 G16 口径）；
-- TIMESTAMP 应用层写入（DATETIME(6) 无 H2 实证 → 用 TIMESTAMP，notification V1:4 同款）；
-- history 表 = flyway_schema_history_parental_plugin（audit AuditPlugin:29,38 / learn V5:4 命名同构）。
-- G10 说明：rev/updated_at 按终稿 DDL 所在表携带（parental_policy/content_rating）；usage/audit 为事件型表不铺满
-- rev+updated_at+deleted_at 三件套（终稿 DDL 优先）；policy/rating 的 DELETE=硬删（设计 §3.2），故无 deleted_at。
-- 实体集（分册1 §2.2）：family_child 家长-儿童关联（批准提案④：auth 零改动/不加 kid 角色）/parental_policy 每儿童一条/
-- content_rating 跨域分级注册表（批准提案②：三档 1/2/3；未分级 fail-open 由消费方口径决定，本表只存记录）/
-- parental_usage_daily 按域日聚合秒数（批准提案①：仅域级秒数，无 per-item）/parental_audit 治理审计。

-- family_child：家长-儿童账户关联（谁管谁）；uk=child_user_id（一儿童一守护人，分册1 §2.3）；status=active/revoked
CREATE TABLE family_child (
    id VARCHAR(36) NOT NULL,
    guardian_user_id VARCHAR(64) NOT NULL,
    child_user_id VARCHAR(64) NOT NULL,
    status VARCHAR(16) NOT NULL,
    created_at TIMESTAMP,
    updated_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_family_child ON family_child (child_user_id);
CREATE INDEX idx_family_child_guardian ON family_child (guardian_user_id, status);

-- parental_policy：每儿童一条策略；Q9 终签默认 enabled=0/daily=60/extension=30（R4:127；SC-06 步5 恰 30min）；
-- PIN 限流列落库（批准提案③：3 次冷却 30s/5 次锁定 5min；多实例安全，分册1 §2.3）；rev 分发变更检测
CREATE TABLE parental_policy (
    child_user_id VARCHAR(64) NOT NULL,
    enabled TINYINT NOT NULL DEFAULT 0,
    daily_limit_minutes INT NOT NULL DEFAULT 60,
    extension_minutes INT NOT NULL DEFAULT 30,
    windows_json VARCHAR(512),
    allowed_domains_json VARCHAR(512),
    max_age_rating INT NULL,
    pin_hash VARCHAR(255) NULL,
    pin_updated_at TIMESTAMP,
    pin_fail_count INT NOT NULL DEFAULT 0,
    pin_locked_until TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    updated_at TIMESTAMP,
    PRIMARY KEY (child_user_id)
);

-- content_rating：跨域内容年龄分级注册表（批准提案②：家长人工设定·三档 1=普通/2=青少年/3=成人，03-卷4A:30 同口径）；
-- domain 闭集 media/book/music/vision/learn/docs/office/games；未分级=fail-open 不拦截（消费方口径，分册1 §4.1）
CREATE TABLE content_rating (
    id VARCHAR(36) NOT NULL,
    domain VARCHAR(16) NOT NULL,
    item_id VARCHAR(64) NOT NULL,
    age_rating INT NOT NULL,
    updated_by VARCHAR(64),
    rev INT NOT NULL DEFAULT 0,
    updated_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_content_rating ON content_rating (domain, item_id);
CREATE INDEX idx_content_rating_domain ON content_rating (domain, rev);

-- parental_usage_daily：使用时长日聚合（批准提案①：仅域级秒数；保留期 90 天=查询/清理口径，ParentalConfig 承载）
CREATE TABLE parental_usage_daily (
    id VARCHAR(36) NOT NULL,
    child_user_id VARCHAR(64) NOT NULL,
    usage_date DATE NOT NULL,
    domain VARCHAR(16) NOT NULL,
    seconds INT NOT NULL DEFAULT 0,
    updated_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_usage_daily ON parental_usage_daily (child_user_id, usage_date, domain);

-- parental_audit：治理动作审计（策略改动/PIN 成败/延长发放；PIN 失败 critical 通知链 B0 预留，本批不发事件）
CREATE TABLE parental_audit (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    child_user_id VARCHAR(64) NULL,
    actor_user_id VARCHAR(64) NULL,
    action VARCHAR(32) NOT NULL,
    detail_json TEXT,
    occurred_at TIMESTAMP NOT NULL
);
CREATE INDEX idx_parental_audit_child ON parental_audit (child_user_id, occurred_at);
