# 03 数据模型 · 卷 M2（§3 meta.db 全量 DDL）

> 母册：03-数据模型详设.md（卷 M1）。

## 3. meta.db 全量 DDL（v1）

> 定位：唯一跨域存储。所有表共享 P1~P6 原则；时间列统一 `ts` 表达式，下文用 `TXT_NOW` 代指 `TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))`。

### 3.1 设置与开关（COM-03/09/16）

```sql
CREATE TABLE IF NOT EXISTS settings (            -- 分 namespace KV；config.toml 是静态配置，这里是运行期习得态
    namespace  TEXT NOT NULL,                    -- net/ui/parental/import/sync/general（闭集，CHECK 约束防键蔓延）
    key        TEXT NOT NULL,
    value      TEXT NOT NULL,
    value_kind TEXT NOT NULL DEFAULT 'text' CHECK(value_kind IN ('text','json','int','bool','time')),
    created_at TXT_NOW, updated_at TXT_NOW,
    PRIMARY KEY (namespace, key)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS experiments (         -- 运行期开关（feed 选择等，02 §3.1 #21 渠道常量之外的用户侧开关）
    id         TEXT PRIMARY KEY NOT NULL,
    enabled    INTEGER NOT NULL DEFAULT 0,
    updated_at TXT_NOW
);
```

KV 而非列式的理由：设置项的集合由功能点滚动扩张（MED/VIS/MUS/BOO/LOB 各有专属键），列式每加一项设置 = 一次 meta 迁移（meta 每次启动都开，迁移面要最小化）；namespace + CHECK 闭集防止旧 media `cfg` 表那种任意键蔓延。已知键示例：`net.server_url`、`net.server_name`、`ui.theme`、`ui.lang`、`parental.<domain>.daily_limit_secs`、`parental.bedtime.start/end`、`import.<client>.done`、`sync.last_full_resync`、`kid_unlock_until`（仅时间戳，PIN 校验走服务端，02 §5.2）。

### 3.2 跨域读缓存（COM-11 首页 / COM-05 通知 / COM-07 更新 / COM-08 崩溃）

```sql
CREATE TABLE IF NOT EXISTS continue_items (      -- COM-11 首页缓存：各域 continue_items() 钩子回写的投影
    domain          TEXT NOT NULL CHECK(domain IN ('media','vision','music','book','lobby','office')),  -- learn 不建 items 视图（04 §4.6）；files 绿地顺延
    item_id         TEXT NOT NULL,
    kind            TEXT NOT NULL DEFAULT 'resume' CHECK(kind IN ('resume','recent','next_up')), -- resume=未完成, recent=最近新增
    title           TEXT NOT NULL,
    subtitle        TEXT,
    cover_thumb_id  TEXT,                        -- -> thumbnails(domain,item_id,variant='t')
    progress_ratio  REAL,                        -- 0~1；kind='resume' 必有
    route           TEXT NOT NULL,               -- 点击跳转目标（域自注册 RouteId，02 §4.2）
    position        INTEGER NOT NULL DEFAULT 0,  -- 排序位（同 kind 内越小越靠前）
    updated_at      TXT_NOW,
    PRIMARY KEY (domain, item_id)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_continue_feed ON continue_items(kind, position, updated_at DESC);

CREATE TABLE IF NOT EXISTS notifications (       -- COM-05 通知中心（02 §5.4：critical 打断/normal 入列/info 静默入库）
    id           TEXT PRIMARY KEY NOT NULL,
    severity     TEXT NOT NULL DEFAULT 'normal' CHECK(severity IN ('critical','normal','info')),
    domain       TEXT,                          -- NULL = 系统级（COM-*）；三级语义见 02 §5.4
    category     TEXT NOT NULL DEFAULT 'system' CHECK(category IN ('system','sync','download','transcode','parental','update','upload')),
    title        TEXT NOT NULL,
    body         TEXT,
    payload_json TEXT, read_at TEXT,                -- 跳转参数（route/id），禁作过滤键；read_at=已读时刻
    created_at   TXT_NOW
);
CREATE INDEX IF NOT EXISTS idx_notif_unread ON notifications(read_at, created_at DESC) WHERE read_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_notif_recent ON notifications(created_at DESC);

CREATE TABLE IF NOT EXISTS update_state (         -- COM-07 更新态（单例行；渠道=编译期常量，本表是运行期探测结果）
    id                 INTEGER PRIMARY KEY CHECK(id = 1),
    channel            TEXT NOT NULL,            -- 由 build.rs 注入的 core::constants::CHANNEL 落一份可读副本
    current_version    TEXT NOT NULL,
    latest_version     TEXT,
    last_check_at      TEXT,
    last_check_status  TEXT CHECK(last_check_status IN ('ok','unsupported','network_error','never')),
    pending_version    TEXT,                     -- 已下载待安装
    artifact_path      TEXT, artifact_sha256 TEXT, -- updates\ 下相对路径；卸载/升级流程只认此列
    downloaded_at      TEXT,
    updated_at         TXT_NOW
);

CREATE TABLE IF NOT EXISTS crash_records (        -- COM-08 崩溃记录（外发默认关，见 §9 脱敏）
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    occurred_at  TXT_NOW,
    phase        TEXT NOT NULL, domain TEXT,        -- startup/domain_load/domain_unload/runtime/shutdown
    kind         TEXT NOT NULL,                  -- panic/abort/mpv_child_exit/sqlite_corrupt
    message_hash TEXT NOT NULL,                  -- 脱敏后 message 的稳定哈希（同崩溃聚合一览）
    stack_top3   TEXT,                           -- 栈顶三帧（02 §7 保留项）
    app_version  TEXT NOT NULL, channel TEXT NOT NULL,
    exported     INTEGER NOT NULL DEFAULT 0,     -- 1=已外发/已由用户导出
    created_at   TXT_NOW
);
CREATE INDEX IF NOT EXISTS idx_crash_recent ON crash_records(occurred_at DESC);
```

### 3.3 缓存与进度投影（跨域读路径）

```sql
CREATE TABLE IF NOT EXISTS thumbnails (           -- 索引在库、blob 在 cache/thumbs（01-盘点 §2 全部域封面共用一套配额）
    domain     TEXT NOT NULL CHECK(domain IN ('media','vision','music','book','office')),  -- 对齐 04 §4.6 items 视图六域（learn 不建视图；files 绿地顺延）
    item_id    TEXT NOT NULL,
    variant    TEXT NOT NULL DEFAULT 't' CHECK(variant IN ('t','f')),  -- t=网格缩略图, f=大图预览；真列化修复旧 vision :t/:f 后缀键误判孤儿
    file       TEXT NOT NULL,                    -- 相对 profiles/<p>/cache/thumbs/ 的路径
    bytes      INTEGER NOT NULL DEFAULT 0,
    width      INTEGER, height INTEGER,
    hit_count  INTEGER NOT NULL DEFAULT 0,
    access_at  TXT_NOW,                          -- LRU 键（替代旧 vision 的 mtime——读缓存用 mtime 是错的）
    created_at TXT_NOW,
    PRIMARY KEY (domain, item_id, variant)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_thumb_lru ON thumbnails(domain, access_at);

CREATE TABLE IF NOT EXISTS presign_urls (         -- 预签名/代理 URL 缓存（§9 敏感列：禁入日志）
    domain       TEXT NOT NULL,
    item_id      TEXT NOT NULL,
    purpose      TEXT NOT NULL CHECK(purpose IN ('direct','proxy','hls')),
    url          TEXT NOT NULL,
    headers_json TEXT, expires_at TEXT NOT NULL, -- headers_json 仅本地用（如 proxy 需 Authorization）
    created_at   TXT_NOW,
    PRIMARY KEY (domain, item_id, purpose)
);
CREATE INDEX IF NOT EXISTS idx_presign_expiry ON presign_urls(expires_at);

CREATE TABLE IF NOT EXISTS playback_progress (    -- 跨域播放进度投影（media/music/vision）；服务端键=(user_id,item_id)
    user_id          TEXT NOT NULL DEFAULT 'local',
    domain           TEXT NOT NULL CHECK(domain IN ('media','music','vision')),
    media_id         TEXT NOT NULL,              -- 服务端 item id
    position_seconds INTEGER NOT NULL DEFAULT 0,
    duration_seconds INTEGER, progress_ratio REAL,
    device_id        TEXT NOT NULL DEFAULT 'unknown',  -- 仅诊断列，不进键（见下）
    completed        INTEGER NOT NULL DEFAULT 0, -- position/duration >= 0.9
    dirty            INTEGER NOT NULL DEFAULT 0, -- 1=待 push（heartbeat/停止时上报）
    created_at       TXT_NOW, updated_at TXT_NOW,
    PRIMARY KEY (user_id, domain, media_id)
);
CREATE INDEX IF NOT EXISTS idx_progress_recent ON playback_progress(user_id, updated_at DESC);

CREATE TABLE IF NOT EXISTS reading_progress (     -- 阅读进度（BOO-04；04 §4.4 实测 ReadingProgress={id,userId,bookId,position,percent,updatedAt}）
    user_id    TEXT NOT NULL DEFAULT 'local',
    book_id    TEXT NOT NULL,
    position   TEXT, chapter TEXT,               -- position=CFI/页码串（服务端字段，语义待 04 §9 #18 盘点）；服务端无 cfi 命名、无 percentage 命名（是 percent）
    percent    INTEGER,                          -- chapter 为客户端派生列（服务端实体无此字段，不同步、不出现在 outbox payload）
    dirty      INTEGER NOT NULL DEFAULT 0,
    created_at TXT_NOW, updated_at TXT_NOW,
    PRIMARY KEY (user_id, book_id)
);
CREATE INDEX IF NOT EXISTS idx_reading_recent ON reading_progress(user_id, updated_at DESC);
```

【确认 db-02 §2.4 更正：服务端播放进度唯一键 = (user_id, item_id)（media V1 与 V3 `uk_playback_user_item`；book 侧以 04 §4.4 实测 ReadingProgress `{id,userId,bookId,position,percent,updatedAt}` 为准——旧料引用的 book-plugin `uk_book_progress` 未经 04 口径复核，以 04 为准），`device_id` 只是 Principal/审计携带、**永不进客户端键**——否则旧客户端「一设备一行」语义会让三设备进度互相覆盖。db-01 §1.2 的 (user_id, domain, media_id) 键在客户端保持（domain 分区投影），与服务端 (user_id,item_id) 在 collapse 时一对一。】

### 3.4 同步游标、家长审计、迁移台账

```sql
CREATE TABLE IF NOT EXISTS sync_state (           -- LOB-27 拉取游标（每实体单调不回退，替旧 app_settings 标量）
    entity       TEXT PRIMARY KEY NOT NULL,      -- 服务端单数实体名：game/favorite/tag/game_tag/emulator_profile/playback_progress/reading_progress
    cursor       INTEGER NOT NULL DEFAULT 0,     -- 服务端 sync_journal.id 高水位
    last_pull_at TEXT,
    full_resync  INTEGER NOT NULL DEFAULT 0,     -- 1=已进入全量重拉（游标回退时置位，完成后清 0）
    updated_at   TXT_NOW
);

CREATE TABLE IF NOT EXISTS parental_events (      -- COM-12 事后审计（拦截 100% 生效/误拦截=0 的可验证依据）
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    domain      TEXT NOT NULL,
    event       TEXT NOT NULL CHECK(event IN ('blocked','time_limit','bedtime','unlock_ok','unlock_fail','filtered_out')),
    item_ref    TEXT,                            -- 被拦截内容标识（标题类文本须脱敏后入库，见 §9）
    detail      TEXT,
    created_at  TXT_NOW
);
CREATE INDEX IF NOT EXISTS idx_parental_recent ON parental_events(created_at DESC);

CREATE TABLE IF NOT EXISTS migration_ledger (     -- 每次 schema 迁移/导入/重建的台账（db-03 §2，§6 详述）
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    db_name       TEXT NOT NULL,                 -- meta/media/vision/music/book/lobby/office/learn/files/registry
    direction     TEXT NOT NULL CHECK(direction IN ('schema','import','rebuild')),
    from_version  INTEGER,
    to_version    INTEGER,
    source_client TEXT,                          -- 导入通道 B 用
    dry_run       INTEGER NOT NULL DEFAULT 0,
    status        TEXT NOT NULL CHECK(status IN ('running','ok','dry-run','failed','rolled-back')),
    rows_affected INTEGER NOT NULL DEFAULT 0,
    started_at    TXT_NOW,
    finished_at   TEXT,
    detail        TEXT                           -- 失败原因/对账差异摘要；禁写完整 payload
);
CREATE INDEX IF NOT EXISTS idx_ledger_db ON migration_ledger(db_name, id DESC);
```

---

