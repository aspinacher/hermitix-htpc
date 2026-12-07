# 03 数据模型 · 卷 44F（上：LMS 内容链 + 报名与进度）

> 母册：03-数据模型详设.md（卷 M1）。下半：卷4F2。


> 母册：03-数据模型详设.md（卷 M1）。


### 4.6 learn.db（第 7 缓存库；S1.5 B7 盘点 11 端点 + 架构稿 §L3.2 表清单对账定稿；迁移 0010）
CREATE TABLE IF NOT EXISTS course (              -- LRN-E01；服务端 V2 草案 learn_course 同构
    id                TEXT PRIMARY KEY NOT NULL,
    user_id           TEXT NOT NULL,             -- owner_user_id（列名统一 §4 全域口径）；owner 单写、成员侧只读
    title             TEXT NOT NULL,
    subtitle         TEXT,
    description       TEXT,
    cover_key         TEXT,                      -- 封面对象 key；二进制走 S3（I2），缩略图复用 vision 512M 档
    subject           TEXT,
    grade_level       TEXT,                      -- LEARN-G18 kid 横切（COM-12 钩子 M 期接线）
    status            TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','published','archived')),
    visibility        TEXT NOT NULL DEFAULT 'private' CHECK(visibility IN ('private','family','shared')),
    estimated_minutes INTEGER,
    published_at      TEXT,
    server_rev        INTEGER NOT NULL DEFAULT 0,   -- 对账预留：V2 草案含 rev；当前恒 0（不写假值，G10）
    server_updated_at TEXT,                         -- 对账预留：V2 草案含 updated_at；NULL=未对齐
    last_pull_at      TXT_NOW,                      -- 镜像拉取时刻（新鲜度/LRU 判据）
    deleted           INTEGER NOT NULL DEFAULT 0,  -- 本地 tombstone（服务端软删 30 天，§L2.1）
    deleted_at        TEXT,
    created_at        TXT_NOW, updated_at TXT_NOW   -- updated_at=本地刷新时刻（G10 兜底下 LWW 基准；与 server_updated_at 两套字段分开，I3）
);
CREATE INDEX IF NOT EXISTS idx_course_owner  ON course(user_id, deleted, updated_at DESC);  -- 我的课程/回收站
CREATE INDEX IF NOT EXISTS idx_course_status ON course(status, deleted) WHERE deleted = 0;    -- published 过滤（发布前置校验）

CREATE TABLE IF NOT EXISTS chapter (             -- LRN-E02；课程内一级分组定序
    id          TEXT PRIMARY KEY NOT NULL,
    course_id   TEXT NOT NULL,
    title       TEXT NOT NULL,
    description TEXT,
    sort_index  INTEGER NOT NULL DEFAULT 0,
    server_rev  INTEGER NOT NULL DEFAULT 0,
    deleted     INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at  TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_chapter_sort ON chapter(course_id, sort_index) WHERE deleted = 0;  -- §L3.2 首层唯一键；镜像 upsert 幂等锚
CREATE INDEX IF NOT EXISTS idx_chapter_course ON chapter(course_id, sort_index);                       -- 课程树构建（含 tombstone 行）

CREATE TABLE IF NOT EXISTS lesson (              -- LRN-E03；最小学习单元，kind 决定跳转目标
    id               TEXT PRIMARY KEY NOT NULL,
    chapter_id       TEXT NOT NULL,
    course_id        TEXT NOT NULL,             -- 冗余列（服务端草案同）：课程全部课时查询免 JOIN
    title            TEXT NOT NULL,
    kind             TEXT NOT NULL CHECK(kind IN ('reading','video','audio','quiz','assignment','exam','external')),
    sort_index       INTEGER NOT NULL DEFAULT 0,
    duration_minutes INTEGER,
    required         INTEGER NOT NULL DEFAULT 1 CHECK(required IN (0,1)),
    server_rev       INTEGER NOT NULL DEFAULT 0,
    deleted          INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at       TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_lesson_chapter ON lesson(chapter_id, sort_index) WHERE deleted = 0;  -- §L3.2 成组注记的二三层同构细化（原文只列首层）
CREATE INDEX IF NOT EXISTS idx_lesson_course ON lesson(course_id, sort_index) WHERE deleted = 0;           -- 进度分母/前置校验（每章节≥1 课时）

CREATE TABLE IF NOT EXISTS lesson_resource (     -- LRN-E04 跨域定位器：只存 ref 不复制内容（不变式①）
    id              TEXT PRIMARY KEY NOT NULL,
    lesson_id       TEXT NOT NULL,
    resource_domain TEXT NOT NULL CHECK(resource_domain IN ('media','vision','music','book','learn','office','files','external')),  -- 2026-12-05 补 files（files 域绿地规划，架构稿 §L1.1 原清单漏登）
    resource_ref    TEXT NOT NULL,              -- 六域 item key / office block id / 外部 URL
    resource_role   TEXT NOT NULL DEFAULT 'primary' CHECK(resource_role IN ('primary','supplementary','reference')),
    sort_index      INTEGER NOT NULL DEFAULT 0,
    note            TEXT,
    server_rev      INTEGER NOT NULL DEFAULT 0,
    deleted         INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at      TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_res_lesson ON lesson_resource(lesson_id, sort_index) WHERE deleted = 0;
CREATE INDEX IF NOT EXISTS idx_res_ref ON lesson_resource(resource_domain, resource_ref);           -- 反向解析（课时跳转 NavStack，§L3.6）

-- ====== 报名与进度（LWW 可冲突实体，进 outbox） ======
CREATE TABLE IF NOT EXISTS enrollment (          -- LRN-E05；用户×课程参与关系
    id               TEXT PRIMARY KEY NOT NULL,
    course_id        TEXT NOT NULL,
    user_id          TEXT NOT NULL,
    status           TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','completed','dropped')),
    progress_percent INTEGER NOT NULL DEFAULT 0, -- **派生值**（completed_required/total_required）：本地按 lesson_progress 计算回写，不同步（§L2.2）
    last_lesson_id   TEXT,
    enrolled_at      TEXT,
    completed_at     TEXT,
    server_rev       INTEGER NOT NULL DEFAULT 0,
    created_at       TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_enroll ON enrollment(course_id, user_id);            -- §L3.2 唯一键
CREATE INDEX IF NOT EXISTS idx_enroll_user ON enrollment(user_id, status, updated_at DESC);

CREATE TABLE IF NOT EXISTS lesson_progress (     -- LRN-E06；报名×课时完成态与位置（可冲突实体）
    id               TEXT PRIMARY KEY NOT NULL,
    enrollment_id    TEXT NOT NULL,
    lesson_id        TEXT NOT NULL,
    status           TEXT NOT NULL DEFAULT 'not_started' CHECK(status IN ('not_started','in_progress','completed')),
    progress_percent INTEGER NOT NULL DEFAULT 0,
    position_str     TEXT,                       -- 播放位/阅读位/页码串（目标域单写者：learn 不写 book/media 进度，§L7）
    started_at       TEXT,
    completed_at     TEXT,
    server_rev       INTEGER NOT NULL DEFAULT 0,
    dirty            INTEGER NOT NULL DEFAULT 0, -- 本地待push标记（与 outbox 追加同事务写，行删后清零；P1）
    created_at       TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_lp ON lesson_progress(enrollment_id, lesson_id);   -- §L3.2 唯一键
CREATE INDEX IF NOT EXISTS idx_lp_lesson ON lesson_progress(lesson_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_lp_dirty ON lesson_progress(dirty, id) WHERE dirty = 1;  -- 重连补推扫描

CREATE TABLE IF NOT EXISTS course_member (       -- LRN-E17；课程成员=可见性（与报名分层）
    id         TEXT PRIMARY KEY NOT NULL,
    course_id  TEXT NOT NULL,
    user_id    TEXT NOT NULL,
    role       TEXT NOT NULL CHECK(role IN ('owner','teacher','student')),
    status     TEXT NOT NULL DEFAULT 'invited' CHECK(status IN ('invited','active','removed')),
    server_rev INTEGER NOT NULL DEFAULT 0,
    created_at TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_cm ON course_member(course_id, user_id);

-- ====== 作业链（单写者，version 自增） ======
