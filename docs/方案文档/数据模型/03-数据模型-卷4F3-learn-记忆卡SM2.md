-- ====== 记忆卡：SM-2 本地排期 + 服务端终态校准 ======
CREATE TABLE IF NOT EXISTS deck (                -- LRN-E13 srv 扩展（V1 三列 + V2 ALTER 列）
    id          TEXT PRIMARY KEY NOT NULL,
    user_id     TEXT NOT NULL,                   -- owner（G16 修复后属主校验全量；共享成员走 deck_member）
    name        TEXT NOT NULL,
    description TEXT,                            -- V2 ADD COLUMN
    visibility  TEXT NOT NULL DEFAULT 'private' CHECK(visibility IN ('private','family','shared')),
    server_rev  INTEGER NOT NULL DEFAULT 0,
    deleted     INTEGER NOT NULL DEFAULT 0, deleted_at TEXT,   -- 服务端 DELETE 为硬删（无回收站，D-LEARN-03）→ 本地 tombstone 仅 UI 层 30 天兜底
    created_at  TXT_NOW, updated_at TXT_NOW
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
    created_at       TXT_NOW, updated_at TXT_NOW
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
    created_at         TXT_NOW                   -- 只追加表：无 updated_at/deleted（P3 例外，架构不变式③）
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
    created_at                  TXT_NOW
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
    created_at  TXT_NOW, updated_at TXT_NOW
);
CREATE UNIQUE INDEX IF NOT EXISTS uk_dm ON deck_member(deck_id, user_id);          -- §L3.2 唯一键
CREATE INDEX IF NOT EXISTS idx_dm_code ON deck_member(share_code) WHERE share_code IS NOT NULL;  -- 入组码查卡组

CREATE TABLE IF NOT EXISTS card_deck_link (      -- LRN-E21；卡片挂课时（0..1：一卡可挂多课时）
    id         TEXT PRIMARY KEY NOT NULL,
    card_id    TEXT NOT NULL,
    lesson_id  TEXT NOT NULL,
    sort_index INTEGER NOT NULL DEFAULT 0,
    server_rev INTEGER NOT NULL DEFAULT 0,
    created_at TXT_NOW, updated_at TXT_NOW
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
    batch_id        TEXT, created_at TXT_NOW
);
CREATE INDEX IF NOT EXISTS idx_outbox_pending ON sync_outbox(pushed, id) WHERE pushed = 0;
CREATE INDEX IF NOT EXISTS idx_outbox_entity  ON sync_outbox(entity_type, entity_id, id DESC);

CREATE TABLE IF NOT EXISTS schema_version (      -- §4 共同件：权威=PRAGMA user_version，本表为可读镜像行
    db_name    TEXT PRIMARY KEY NOT NULL DEFAULT 'learn',
    version    INTEGER NOT NULL DEFAULT 1,
    applied_at TEXT,
    note       TEXT
);
```

索引理由：`idx_card_due(user_id,due_at) WHERE deleted=0` 是复习队列的本地主路径——服务端 `dueQueue` limit 硬编码 50 且无 deck_id（D-LEARN-01/02），客户端按本地全量 due 排序 + 按 deck 本地过滤兜底，与服务端分批重拉互补；`idx_card_deck(deck_id,deleted,due_at)` 同索引前缀服务卡组内列表（服务端 ORDER BY created_at 的全量兜底）。`idx_rl_user(user_id,reviewed_at DESC)` 服务本地统计聚合（服务端 days 硬编码 7、仅 (day,reviews,correct) 三列，LEARN-G05/G14 兜底），`idx_rl_batch` 支撑重推去重比对（G13）。进度表按「报名×课时」唯一键 + `idx_lp_dirty` 部分索引只扫待推进行（重连补推的输入清单）；`uk_attempt`/`uk_sub`/`uk_enroll` 等唯一键与 §L3.2 清单逐字对齐（镜像 upsert 幂等锚），均落**部分唯一索引**（WHERE deleted=0）以兼容 tombstone 行复用 sort/version 位。`idx_res_ref` 是课时跳转的反向解析（§L3.6 不经网络的 NavStack）。outbox 两索引与 §5.1 逐字同构。

差异清单（B7 盘点 ↔ 客户端表设计，处置口径以盘点原文为准）：
- **D-LEARN-03（G10）写路由缺 LWW/软删仲裁字段**：镜像表全部 `updated_at` **本地自管**（G10 原文兜底）+ `server_rev/server_updated_at` 两列**对账预留**（V2 ADD COLUMN 落地后回填，当前恒 0/NULL、不写假值）；deck/card 服务端 DELETE 为硬删无回收站 → 本地 tombstone 仅 UI 层 30 天兜底，不做「可恢复」假闭环；危险标注「本地恒赢覆盖教师批改」已由「冲突显式提示」处置收纳，M+1 服务端补 rev 后回归正常 LWW（改查询/仲裁不改表结构）。
- **D-LEARN-04（G13）评级无幂等键、重复上报双写 review_log**：`review_outbox.batch_id`（客户端 UUIDv4）为幂等键 + `attempts/last_error` 重试预算；服务端 `/api/learn/review/report` 批量路由落地前，客户端单条重发也带 batch_id 去重键；`review_log` 只追加（含 prev_*/next_* 快照，LEARN-G19）是对账唯一真相。
- **D-LEARN-01/02（G04/G15）复习队列上限 50 硬编码 + 无卡组维度**：`idx_card_due` 支持本地全量 due 排序 + 按 deck 本地过滤（服务端 50 上限下分批重拉兜底，SC-L09 按此路径验收）。
- **SM-2 权威位（v1.1，2026-11-27 已终签）**：`card` 调度态列=**本地计算写入**（离线缓存排期），重连后服务端 recompute 终态**覆盖**本地镜像（收敛校准）；`ease` 以整型百分值存储（250=2.50，防 REAL 舍入漂移导致金样失配）；状态（new/learning/review/relearning/graduated）**派生不落库**（§L2.5 原文）。
- **T-LEARN-05 LMS 18 端点族服务端先行**：`course`~`answer` 13 张镜像表 v1 **只拉不写**、不进 outbox；LMS 端点落地 = ADR-LRN-01 后开写，白名单同步扩容（同 music/book 不阻塞先例）。
- **表名口径**：§L3.2 表清单原名（course/card/review_log…）逐字采用，**不发明** `learn_*` 前缀（服务端 MySQL 表名是 `learn_*`，客户端库名前缀已足够区分）；跨库引用一律带库别名 `learn.course`（§1.2 重名铁律）。
- **不建 items 视图**：域稿 §L3.2 表清单无 items 投影实体（课程/卡组=学习工作流容器，非 COM-04 items 族），04 §4.6 登记表无 learn 行一致；M1 聚合若收录课程/卡组=新裁定，视图加建不动表结构。
- **不建第二份 sync_state**：LRN-E19 落 meta.db `scope='learn'`（§3.4 跨域唯一存储）。
- **§L3.2 唯一键细化**：成组注记只列首层 `(course_id,sort_index)`，二三层按同构父键定唯一（lesson→(chapter_id,sort_index)、lesson_resource→(lesson_id,sort_index)），均落部分唯一索引。
- **LEARN-G16（P0 安全）已修复留证**：commit `36acee5` 后 11 路由全量属主校验、越权 404；客户端镜像表 `user_id` 列仅作溯源/读取过滤，不再需要客户端越权兜底。

SQLite 内存实测（替代静态自检，2026-11-27）：建库 21 表（19 业务 + sync_outbox + schema_version）+ 39 索引；DDL 二次执行全部 `IF NOT EXISTS` 幂等；灌数链路 course→chapter→lesson / enrollment→lesson_progress / exam→question→attempt→answer / deck→card→review_log→review_outbox 全通；复习队列本地排序（`idx_card_due`）、统计按日聚合（`idx_rl_user`）、幂等 upsert（OR REPLACE + ON CONFLICT）通过；负例 8 种全部拦截：grade=4 越界（CHECK 0..3）、lesson.kind 非闭集、question.kind 非闭集、attempts_allowed=0、answer 同 (attempt,question) 重复、enrollment 同 (course,user) 重复、attempt 同 (exam,user,no) 重复、chapter 同 (course,sort) 重复。

演进注意：①v1 记忆卡族（deck/card/review_log/review_outbox/deck_member）是唯一可写面，LMS 12 表只拉不写；②outbox v1 本地堆积带 base_cursor，服务端注册 learn 实体 + ADR-LRN-01 后一次性回放（同 office 形态）；③G10 危险收敛路径=服务端 V2 ADD COLUMN 落地后回填 server_rev/server_updated_at，仲裁从「本地自管 + 冲突提示」切到正常 LWW；④rebuild 口径：课程链镜像表=直接清空重建（通道 A 分页回灌），review_log/review_outbox 不可重建（本地对账真相，rebuild 前整库快照，db-03 快照闸）；⑤`card.lesson_id` 冗余快照与 card_deck_link 归一关系并存——服务端 V2 ALTER 加 lesson_id 后客户端以 card_deck_link 为准，该列仅镜像回显。



