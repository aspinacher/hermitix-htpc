-- V5__learn_lms_schema.sql（G6 LMS · B1 数据模型批：LMS 13 表全集；终稿 = docs/方案文档/学习领域/
-- LMS主体契约设计-2026-12-16（索引 §1.2/§7）+ 分册1 §2 数据模型）
-- 版本号纪律（分册1 §2.2）：卷4/4b 草案名 V2 失效——本插件实有 V1 schema/V2 deck_storage/V3 deck_password/
-- V4 deck_share（db/migration 实测）→ 顺延 V5；history 表 = flyway_schema_history_learn_plugin（LearnPlugin.java:22,30）。
-- MySQL8 + H2（MODE=MySQL）双兼容（V4 同口径，media V12/vision V11 同款）：无 ENGINE/CHARSET 子句、
-- VARCHAR(36) 主键、标准 CREATE UNIQUE INDEX（H2 实证形态，不用内联 CONSTRAINT）、TIMESTAMP NULL（应用层写入）、
-- 无外键约束（归属/可见性校验全在端点层，与 V1 的 G16 口径一致；B1 只建表+mapper，端点校验 B2）。
-- LEARN-G10 修订（分册1 §2.2）：全部 13 表带 rev + updated_at + deleted_at（既有表无此三列）。
-- 方言项（卷4b 迁移纪律注）：TINYINT（required/allow_late/shuffle_questions；H2 MODE=MySQL 原生支持，
-- docs V6/media V4 同款）与 TEXT（H2 MODE=MySQL 为 CLOB 别名，media V1/vision V2/audit V1 同款）均 H2 实证形态；
-- DDL 避开方言函数（LEARN-G20 前科，无 DATE_SUB 等）。
-- 实体映射（分册1 §2.1）：E01 learn_course / E02 learn_chapter / E03 learn_lesson / E04 learn_lesson_resource /
-- E05 learn_enrollment / E06 learn_lesson_progress / E17 learn_course_member / E07 learn_assignment /
-- E08 learn_submission / E09 learn_exam / E10 learn_question / E11 learn_attempt / E12 learn_answer。
-- 不新建（分册1 §2.1）：卡组共享成员表（已有 learn_deck_share，V4）；计划表（LRN-06 Could，v1 不建，§7③）。
-- 卷4b 草案 learn_deck_member 不建——卡组共享载体已 = learn_deck_share，LMS 不复用卡组共享路由（分册1 §1.2 边界4）。
-- 既有表 ALTER 增量（卷4b L5.2 尾注清单）不并入本迁移——独立子批待裁定（分册1 §2.3/§7⑤）。

-- learn_course（E01）：顶层容器；status=draft/published/archived、visibility=private/family/shared（枚举照卷4b）
CREATE TABLE learn_course (
    id VARCHAR(36) NOT NULL,
    owner_user_id VARCHAR(64) NOT NULL,
    title VARCHAR(255) NOT NULL,
    subtitle VARCHAR(255),
    description TEXT,
    cover_key VARCHAR(512),
    subject VARCHAR(64),
    grade_level VARCHAR(32),
    status VARCHAR(16) NOT NULL, -- draft/published/archived
    visibility VARCHAR(16) NOT NULL, -- private/family/shared
    estimated_minutes INT,
    published_at TIMESTAMP,
    created_at TIMESTAMP,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_course_owner ON learn_course (owner_user_id, deleted_at);
CREATE INDEX idx_learn_course_status ON learn_course (status, deleted_at);

-- learn_chapter（E02）：课程一级分组，course_id+sort_index 定序；一层嵌套
CREATE TABLE learn_chapter (
    id VARCHAR(36) NOT NULL,
    course_id VARCHAR(36) NOT NULL,
    title VARCHAR(255) NOT NULL,
    sort_index INT NOT NULL DEFAULT 0,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_chapter_course ON learn_chapter (course_id, sort_index);

-- learn_lesson（E03）：最小学习单元；course_id 冗余免 JOIN；kind 七值
CREATE TABLE learn_lesson (
    id VARCHAR(36) NOT NULL,
    chapter_id VARCHAR(36) NOT NULL,
    course_id VARCHAR(36) NOT NULL, -- 冗余免 JOIN
    title VARCHAR(255) NOT NULL,
    kind VARCHAR(16) NOT NULL, -- reading/video/audio/quiz/assignment/exam/external
    sort_index INT NOT NULL DEFAULT 0,
    duration_minutes INT,
    required TINYINT NOT NULL DEFAULT 1,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_lesson_chapter ON learn_lesson (chapter_id, sort_index);

-- learn_lesson_resource（E04）：六域 ID 级定位器；不变式①：只存 ref 不复制内容（卷1 §L1.3）
CREATE TABLE learn_lesson_resource (
    id VARCHAR(36) NOT NULL,
    lesson_id VARCHAR(36) NOT NULL,
    resource_domain VARCHAR(16) NOT NULL, -- media/vision/music/book/learn/office/external
    resource_ref VARCHAR(255) NOT NULL, -- 六域 item key / office block id / 外部 URL
    resource_role VARCHAR(16) NOT NULL DEFAULT 'primary', -- primary/supplementary/reference
    sort_index INT NOT NULL DEFAULT 0,
    note VARCHAR(512),
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_res_lesson ON learn_lesson_resource (lesson_id, sort_index);

-- learn_enrollment（E05）：用户×课程参与关系；uk(course_id,user_id)；status 三态；progress_percent 为派生值（客户端算回写不同步）
CREATE TABLE learn_enrollment (
    id VARCHAR(36) NOT NULL,
    course_id VARCHAR(36) NOT NULL,
    user_id VARCHAR(64) NOT NULL,
    status VARCHAR(16) NOT NULL, -- active/completed/dropped
    enrolled_at TIMESTAMP,
    completed_at TIMESTAMP,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_learn_enroll ON learn_enrollment (course_id, user_id);

-- learn_lesson_progress（E06）：报名×课时完成态与位置；uk(enrollment_id,lesson_id)；同步白名单实体（v1 停发 push，B4 接线）
CREATE TABLE learn_lesson_progress (
    id VARCHAR(36) NOT NULL,
    enrollment_id VARCHAR(36) NOT NULL,
    lesson_id VARCHAR(36) NOT NULL,
    status VARCHAR(16) NOT NULL, -- not_started/in_progress/completed
    progress_percent INT NOT NULL DEFAULT 0,
    position_str VARCHAR(512), -- 播放位/阅读位/页码串
    started_at TIMESTAMP,
    completed_at TIMESTAMP,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_learn_lp ON learn_lesson_progress (enrollment_id, lesson_id);
CREATE INDEX idx_learn_lp_lesson ON learn_lesson_progress (lesson_id);

-- learn_course_member（E17）：成员=可见性层（与报名分层）；role=owner/teacher/student；status=invited/active/removed
CREATE TABLE learn_course_member (
    id VARCHAR(36) NOT NULL,
    course_id VARCHAR(36) NOT NULL,
    user_id VARCHAR(64) NOT NULL,
    role VARCHAR(16) NOT NULL, -- owner/teacher/student
    status VARCHAR(16) NOT NULL, -- invited/active/removed
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_learn_cm ON learn_course_member (course_id, user_id);

-- learn_assignment（E07）：作业；submission_type=text/file/url/none；due_at/max_score/allow_late
CREATE TABLE learn_assignment (
    id VARCHAR(36) NOT NULL,
    course_id VARCHAR(36) NOT NULL,
    lesson_id VARCHAR(36),
    title VARCHAR(255) NOT NULL,
    description TEXT,
    submission_type VARCHAR(16) NOT NULL, -- text/file/url/none
    due_at TIMESTAMP,
    max_score INT,
    allow_late TINYINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_asg_course ON learn_assignment (course_id);

-- learn_submission（E08）：版本化提交；uk(assignment_id,user_id,version)；status 四态 draft/submitted/graded/returned
CREATE TABLE learn_submission (
    id VARCHAR(36) NOT NULL,
    assignment_id VARCHAR(36) NOT NULL,
    enrollment_id VARCHAR(36) NOT NULL,
    user_id VARCHAR(64) NOT NULL,
    version INT NOT NULL,
    content_text TEXT,
    file_key VARCHAR(512),
    url VARCHAR(1024),
    status VARCHAR(16) NOT NULL, -- draft/submitted/graded/returned
    submitted_at TIMESTAMP,
    score INT,
    feedback TEXT,
    graded_by VARCHAR(64),
    graded_at TIMESTAMP,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_learn_sub ON learn_submission (assignment_id, user_id, version);

-- learn_exam（E09）：考试；时长/次数/时间窗（open_at/close_at）；shuffle_questions
CREATE TABLE learn_exam (
    id VARCHAR(36) NOT NULL,
    course_id VARCHAR(36) NOT NULL,
    title VARCHAR(255) NOT NULL,
    description TEXT,
    duration_minutes INT,
    max_score INT,
    pass_score INT,
    attempts_allowed INT NOT NULL DEFAULT 1,
    open_at TIMESTAMP,
    close_at TIMESTAMP,
    shuffle_questions TINYINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_exam_course ON learn_exam (course_id);

-- learn_question（E10）：考题；kind 六值；answer_json 服务端按 attempt 状态脱敏下发（分册1 §3.3）
CREATE TABLE learn_question (
    id VARCHAR(36) NOT NULL,
    exam_id VARCHAR(36) NOT NULL,
    kind VARCHAR(16) NOT NULL, -- single_choice/multi_choice/true_false/fill_blank/short_answer/essay
    stem TEXT NOT NULL,
    options_json TEXT,
    answer_json TEXT, -- 正确答案；服务端按 attempt 状态脱敏下发
    score INT NOT NULL DEFAULT 1,
    sort_index INT NOT NULL DEFAULT 0,
    explanation TEXT,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE INDEX idx_learn_q_exam ON learn_question (exam_id, sort_index);

-- learn_attempt（E11）：作答会话；uk(exam_id,user_id,attempt_no)；status 四态 in_progress/submitted/graded/expired
CREATE TABLE learn_attempt (
    id VARCHAR(36) NOT NULL,
    exam_id VARCHAR(36) NOT NULL,
    user_id VARCHAR(64) NOT NULL,
    attempt_no INT NOT NULL,
    status VARCHAR(16) NOT NULL, -- in_progress/submitted/graded/expired
    started_at TIMESTAMP,
    submitted_at TIMESTAMP,
    duration_used_sec INT,
    score INT,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_learn_attempt ON learn_attempt (exam_id, user_id, attempt_no);

-- learn_answer（E12）：尝试×题目作答；uk(attempt_id,question_id)；submitted 后只读（端点层纪律）
CREATE TABLE learn_answer (
    id VARCHAR(36) NOT NULL,
    attempt_id VARCHAR(36) NOT NULL,
    question_id VARCHAR(36) NOT NULL,
    response_json TEXT,
    awarded_score INT,
    graded_by VARCHAR(64),
    graded_at TIMESTAMP,
    updated_at TIMESTAMP,
    rev INT NOT NULL DEFAULT 0,
    deleted_at TIMESTAMP,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX uk_learn_answer ON learn_answer (attempt_id, question_id);
CREATE INDEX idx_learn_ans_question ON learn_answer (question_id);
