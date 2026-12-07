# 03 数据模型 · 卷 44F（下：作业链 + 考试链 + 记忆卡 SM-2）

> 母册：03-数据模型详设.md（卷 M1）。上半：卷4F1。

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
    created_at       TXT_NOW, updated_at TXT_NOW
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
    created_at     TXT_NOW, updated_at TXT_NOW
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
    created_at       TXT_NOW, updated_at TXT_NOW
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
    created_at   TXT_NOW, updated_at TXT_NOW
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
    created_at         TXT_NOW, updated_at TXT_NOW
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
    created_at    TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_answer ON answer(attempt_id, question_id);
CREATE INDEX IF NOT EXISTS idx_ans_question ON answer(question_id);                      -- 按题目聚合得分（本地统计）

