-- 0010 learn.db（第 7 缓存库）：全表缓存镜像/本地优先；rusqlite bundled 单栈
-- ====== LMS 内容链（T-LEARN-05：18 端点族服务端先行 → v1 只拉不写、不进 outbox） ======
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
    last_pull_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),  -- 镜像拉取时刻（新鲜度/LRU 判据）
    deleted           INTEGER NOT NULL DEFAULT 0,  -- 本地 tombstone（服务端软删 30 天，§L2.1）
    deleted_at        TEXT,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))   -- updated_at=本地刷新时刻（G10 兜底下 LWW 基准；与 server_updated_at 两套字段分开，I3）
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
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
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
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_lesson_chapter ON lesson(chapter_id, sort_index) WHERE deleted = 0;  -- §L3.2 成组注记的二三层同构细化（原文只列首层）
CREATE INDEX IF NOT EXISTS idx_lesson_course ON lesson(course_id, sort_index) WHERE deleted = 0;           -- 进度分母/前置校验（每章节≥1 课时）

CREATE TABLE IF NOT EXISTS lesson_resource (     -- LRN-E04 跨域定位器：只存 ref 不复制内容（不变式①）
    id              TEXT PRIMARY KEY NOT NULL,
    lesson_id       TEXT NOT NULL,
    resource_domain TEXT NOT NULL CHECK(resource_domain IN ('media','vision','music','book','learn','office','external')),
    resource_ref    TEXT NOT NULL,              -- 六域 item key / office block id / 外部 URL
    resource_role   TEXT NOT NULL DEFAULT 'primary' CHECK(resource_role IN ('primary','supplementary','reference')),
    sort_index      INTEGER NOT NULL DEFAULT 0,
    note            TEXT,
    server_rev      INTEGER NOT NULL DEFAULT 0,
    deleted         INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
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
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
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
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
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
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_cm ON course_member(course_id, user_id);

-- ====== 作业链（单写者，version 自增） ======
CREATE TABLE IF NOT EXISTS assignment (          -- LRN-E07
    id               TEXT PRIMARY KEY NOT NULL,
    course_id        TEXT NOT NULL,
    lesson_id        TEXT,
    title            TEXT NOT NULL,
    description      TEXT,
    submission_type  TEXT NOT NULL CHECK(submission_type IN ('text','file','url','none')),
    due_at           TEXT,
    max_score        INTEGER,
    allow_late       INTEGER NOT NULL DEFAULT 0 CHECK(allow_late IN (0,1)),
    server_rev       INTEGER NOT NULL DEFAULT 0,
    deleted          INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_asg_course ON assignment(course_id, due_at) WHERE deleted = 0;  -- 课程作业列表 + 到期提示（COM-05）

CREATE TABLE IF NOT EXISTS submission (          -- LRN-E08；学员×作业的版本化提交
    id             TEXT PRIMARY KEY NOT NULL,
    assignment_id  TEXT NOT NULL,
    enrollment_id  TEXT NOT NULL,
    user_id        TEXT NOT NULL,
    version        INTEGER NOT NULL DEFAULT 1,
    content_text   TEXT,
    file_key       TEXT,                        -- 作业附件对象 key（I2 二进制走 S3）
    url            TEXT,
    status         TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','submitted','graded','returned')),
    submitted_at   TEXT,
    score          INTEGER,
    feedback       TEXT,
    graded_by      TEXT,
    graded_at      TEXT,
    server_rev     INTEGER NOT NULL DEFAULT 0,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_sub ON submission(assignment_id, user_id, version);   -- §L3.2 唯一键
CREATE INDEX IF NOT EXISTS idx_sub_user ON submission(user_id, status, updated_at DESC);   -- 我的作业

-- ====== 考试链（answer_json 缓存不渲染） ======
CREATE TABLE IF NOT EXISTS exam (                -- LRN-E09
    id               TEXT PRIMARY KEY NOT NULL,
    course_id        TEXT NOT NULL,
    title            TEXT NOT NULL,
    description      TEXT,
    duration_minutes INTEGER,
    question_count   INTEGER,                    -- 冗余统计列（服务端草案同）：列表免 COUNT
    max_score        INTEGER,
    pass_score       INTEGER,
    attempts_allowed INTEGER NOT NULL DEFAULT 1 CHECK(attempts_allowed >= 1),
    open_at          TEXT,
    close_at         TEXT,
    shuffle_questions INTEGER NOT NULL DEFAULT 0 CHECK(shuffle_questions IN (0,1)),
    server_rev       INTEGER NOT NULL DEFAULT 0,
    deleted          INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_exam_course ON exam(course_id, open_at) WHERE deleted = 0;

CREATE TABLE IF NOT EXISTS question (            -- LRN-E10；答案字段仅 graded 后对学员下发
    id           TEXT PRIMARY KEY NOT NULL,
    exam_id      TEXT NOT NULL,
    kind         TEXT NOT NULL CHECK(kind IN ('single_choice','multi_choice','true_false','fill_blank','short_answer','essay')),
    stem         TEXT NOT NULL,
    options_json TEXT,                           -- [{key,text}]（payload，禁作过滤键 P4）
    answer_json  TEXT,                           -- 正确答案：**缓存但不渲染**——服务端 graded 前已脱敏 + 本地 UI 双防（§L3.2 要点原文）
    score        INTEGER NOT NULL DEFAULT 1,
    sort_index   INTEGER NOT NULL DEFAULT 0,
    explanation  TEXT,
    server_rev   INTEGER NOT NULL DEFAULT 0,
    deleted      INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_q_exam ON question(exam_id, sort_index) WHERE deleted = 0;

CREATE TABLE IF NOT EXISTS attempt (             -- LRN-E11；学员×考试的一次作答会话
    id                 TEXT PRIMARY KEY NOT NULL,
    exam_id            TEXT NOT NULL,
    user_id            TEXT NOT NULL,
    attempt_no         INTEGER NOT NULL DEFAULT 1,
    status             TEXT NOT NULL DEFAULT 'in_progress' CHECK(status IN ('in_progress','submitted','graded','expired')),
    started_at         TEXT,
    submitted_at       TEXT,
    duration_used_sec  INTEGER,
    score              INTEGER,
    server_rev         INTEGER NOT NULL DEFAULT 0,
    created_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_attempt ON attempt(exam_id, user_id, attempt_no);   -- §L3.2 唯一键
CREATE INDEX IF NOT EXISTS idx_attempt_user ON attempt(user_id, status, started_at DESC); -- in_progress 不同步（§L3.4），查询侧仍可见

CREATE TABLE IF NOT EXISTS answer (              -- LRN-E12；尝试×题目的作答
    id            TEXT PRIMARY KEY NOT NULL,
    attempt_id    TEXT NOT NULL,
    question_id   TEXT NOT NULL,
    response_json TEXT,                          -- payload（禁作过滤键 P4）
    awarded_score INTEGER,
    graded_by     TEXT,
    graded_at     TEXT,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_answer ON answer(attempt_id, question_id);
CREATE INDEX IF NOT EXISTS idx_ans_question ON answer(question_id);                      -- 按题目聚合得分（本地统计）

-- ====== 记忆卡：SM-2 本地排期 + 服务端终态校准 ======
CREATE TABLE IF NOT EXISTS deck (                -- LRN-E13 srv 扩展（V1 三列 + V2 ALTER 列）
    id          TEXT PRIMARY KEY NOT NULL,
    user_id     TEXT NOT NULL,                   -- owner（G16 修复后属主校验全量；共享成员走 deck_member）
    name        TEXT NOT NULL,
    description TEXT,                            -- V2 ADD COLUMN
    visibility  TEXT NOT NULL DEFAULT 'private' CHECK(visibility IN ('private','family','shared')),
    server_rev  INTEGER NOT NULL DEFAULT 0,
    deleted     INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,   -- 服务端 DELETE 为硬删（无回收站，D-LEARN-03）→ 本地 tombstone 仅 UI 层 30 天兜底
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_deck_user ON deck(user_id, deleted, updated_at DESC);   -- 卡组列表（服务端全量无分页兜底）

CREATE TABLE IF NOT EXISTS card (                -- LRN-E14 srv 扩展 + 本地 SM-2 写列
    id               TEXT PRIMARY KEY NOT NULL,
    deck_id          TEXT NOT NULL,
    user_id          TEXT NOT NULL,
    front            TEXT NOT NULL,              -- v1 纯文本（LEARN-G01；markdown 子集仅显示）
    back             TEXT NOT NULL,
    tags_json        TEXT,                       -- V2 ADD COLUMN；payload 禁作过滤键（P4）
    lesson_id        TEXT,                       -- 卡片挂课时（LRN-E21 关系归一到 card_deck_link，本列为冗余快照）
    ease             INTEGER NOT NULL DEFAULT 250 CHECK(ease BETWEEN 130 AND 350),  -- SM-2 ease：初值 250/下限 130/上限 350（Sm2.java 实证；整型存百分值×100，防 REAL 舍入漂移）
    interval_days    INTEGER NOT NULL DEFAULT 0,  -- 建卡初值 0（服务端 POST cards 实证）；首次评级 grade>=1 进 learning
    due_at           TEXT NOT NULL,               -- 本地 SM-2 计算结果（离线缓存排期）；服务端终态权威=重连后覆盖校准
    lapses           INTEGER NOT NULL DEFAULT 0,
    last_grade       INTEGER CHECK(last_grade BETWEEN 0 AND 3),  -- 四档评级（Sm2.java:24-49 1:1 复刻）
    last_reviewed_at TEXT,
    share_code       TEXT,                       -- V2 ADD COLUMN（家庭共享入组码）
    server_rev       INTEGER NOT NULL DEFAULT 0,
    deleted          INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_card_deck ON card(deck_id, deleted, due_at);                    -- 卡组内卡片（ORDER BY created_at，服务端口径）
CREATE INDEX IF NOT EXISTS idx_card_due  ON card(user_id, due_at) WHERE deleted = 0;           -- 复习队列本地排序（D-LEARN-01 服务端 limit 50 硬编码兜底）+ D-LEARN-02 按卡组本地过滤
CREATE INDEX IF NOT EXISTS idx_card_lesson ON card(lesson_id) WHERE lesson_id IS NOT NULL AND deleted = 0;

CREATE TABLE IF NOT EXISTS review_log (          -- LRN-E15；只追加不更新（对账与统计唯一真相）
    id                 TEXT PRIMARY KEY NOT NULL,
    card_id            TEXT NOT NULL,
    user_id            TEXT NOT NULL,
    grade              INTEGER NOT NULL CHECK(grade BETWEEN 0 AND 3),
    elapsed_ms         INTEGER,
    prev_ease          INTEGER,                  -- LEARN-G19 调度快照（对账可回溯）
    prev_interval_days INTEGER,
    next_ease          INTEGER,
    next_interval_days INTEGER,
    due_at             TEXT,
    reviewed_at        TEXT NOT NULL,            -- LEARN-G12：服务端 LocalDateTime 无时区 → 按「部署时区」假设归一化，差值 >5min 提示
    source             TEXT NOT NULL DEFAULT 'client' CHECK(source IN ('client','server')),
    batch_id           TEXT,                     -- 上报批次（LEARN-G13 幂等去重键）
    created_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))  -- 只追加表：无 updated_at/deleted（P3 例外，架构不变式③）
);
CREATE INDEX IF NOT EXISTS idx_rl_card ON review_log(card_id, reviewed_at);
CREATE INDEX IF NOT EXISTS idx_rl_user ON review_log(user_id, reviewed_at DESC);     -- stats 本地聚合（服务端 days 硬编码 7 兜底，LEARN-G05/14）
CREATE INDEX IF NOT EXISTS idx_rl_batch ON review_log(batch_id) WHERE batch_id IS NOT NULL;  -- 重推去重比对

CREATE TABLE IF NOT EXISTS review_outbox (       -- LRN-E18；离线评级队列（单向 push）
    id                          INTEGER PRIMARY KEY AUTOINCREMENT,
    card_id                     TEXT NOT NULL,
    grade                       INTEGER NOT NULL CHECK(grade BETWEEN 0 AND 3),
    client_computed_ease        INTEGER NOT NULL,
    client_computed_interval_days INTEGER NOT NULL,
    client_computed_due_at      TEXT NOT NULL,
    graded_at                   TEXT NOT NULL,
    batch_id                    TEXT NOT NULL,   -- 客户端 UUIDv4（§5.2 幂等键；重发同值整批去重）
    pushed                      INTEGER NOT NULL DEFAULT 0,
    attempts                    INTEGER NOT NULL DEFAULT 0, last_error TEXT,  -- 8 次后 pushed=-1 待人工（§5.2 重试预算）
    created_at                  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_ro_pending ON review_outbox(pushed, id) WHERE pushed = 0;
CREATE INDEX IF NOT EXISTS idx_ro_card ON review_outbox(card_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_ro_batch ON review_outbox(batch_id);

CREATE TABLE IF NOT EXISTS deck_member (         -- LRN-E16；家庭共享卡组权限载体
    id          TEXT PRIMARY KEY NOT NULL,
    deck_id     TEXT NOT NULL,
    user_id     TEXT NOT NULL,
    role        TEXT NOT NULL CHECK(role IN ('owner','editor','viewer')),
    status      TEXT NOT NULL DEFAULT 'invited' CHECK(status IN ('invited','active','removed')),
    invited_by  TEXT,
    share_code  TEXT,
    server_rev  INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_dm ON deck_member(deck_id, user_id);          -- §L3.2 唯一键
CREATE INDEX IF NOT EXISTS idx_dm_code ON deck_member(share_code) WHERE share_code IS NOT NULL;  -- 入组码查卡组

CREATE TABLE IF NOT EXISTS card_deck_link (      -- LRN-E21；卡片挂课时（0..1：一卡可挂多课时）
    id         TEXT PRIMARY KEY NOT NULL,
    card_id    TEXT NOT NULL,
    lesson_id  TEXT NOT NULL,
    sort_index INTEGER NOT NULL DEFAULT 0,
    server_rev INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_cdl ON card_deck_link(card_id, lesson_id);   -- §L3.2 唯一键
CREATE INDEX IF NOT EXISTS idx_cdl_lesson ON card_deck_link(lesson_id, sort_index);

CREATE TABLE IF NOT EXISTS sync_outbox (         -- §5.1 逐字复用：learn 业务写与本表追加同库同事务（§1.5 红线）
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type     TEXT NOT NULL,               -- lesson_progress/enrollment/deck/card/review_log/submission/attempt/graded、deck_member/course_member/assignment/exam/question/lesson_resource/card_deck_link（ADR-LRN-01 前仅 v1 记忆卡族可写）
    entity_id       TEXT NOT NULL,
    op              TEXT NOT NULL CHECK(op IN ('upsert','delete')),
    payload         TEXT,
    payload_version INTEGER NOT NULL DEFAULT 1,
    client_seq      INTEGER NOT NULL,
    base_cursor     INTEGER,                     -- v1 停发 push（LEARN-G11 未注册实体名单）→ 本地堆积带 base_cursor，注册 + ADR-LRN-01 后一次性回放
    pushed          INTEGER NOT NULL DEFAULT 0,
    attempts        INTEGER NOT NULL DEFAULT 0, last_error TEXT,
    force_flag      INTEGER NOT NULL DEFAULT 0,
    batch_id        TEXT, created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON sync_outbox(pushed, id) WHERE pushed = 0;
CREATE INDEX IF NOT EXISTS idx_outbox_entity  ON sync_outbox(entity_type, entity_id, id DESC);

CREATE TABLE IF NOT EXISTS schema_version (      -- §4 共同件：权威=PRAGMA user_version，本表为可读镜像行
    db_name    TEXT PRIMARY KEY NOT NULL DEFAULT 'learn',
    version    INTEGER NOT NULL DEFAULT 1,
    applied_at TEXT,
    note       TEXT
);
