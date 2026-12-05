//! book.reader：阅读器业务模块（BOO-04 阅读进度/书签/笔记 + BOO-11 多格式渲染 +
//! BOO-12 排版 + BOO-13 翻页导航，M7-c 派工）。
//!
//! 范围（派工单口径，源=docs/需求文档/领域细分/书籍领域/契约盘点.md + 03 卷 §4.4）：
//! - 阅读直链：GET /api/books/{id}/read → presign JSON `{bookId,format,url,
//!   expiresInSeconds}`（TTL 默认 900s 可配；**非 206 二进制、非章节内容端点**，
//!   PDF 直开 / EPUB 客户端自理）→ 字节拉取经 `net::download::DownloadEngine`
//!   （B1 全域唯一下载，music M6-c player 同款）；任意 id 可 presign（BOO-G01）；
//! - **渲染范围 pdf/epub**（03 §4.4 DDL format CHECK 闭集；布局稿 §4.4「reader
//!   EPUB/CBZ 渲染」文字含 CBZ 与 DDL 冲突，**以 DDL 为准**，cbz 拒渲染并提示，
//!   登记待裁）；
//! - 阅读进度（BOO-04，唯二 verified）：GET/PUT `/api/books/{id}/progress`
//!   双形态 DTO（无记录 `{bookId,position 空串,percent:0}` / 有记录实体
//!   `{id,userId,bookId,position,percent,updatedAt}`）+ position **不透明串**
//!   （BOO-G03 无 cfi/chapter 语义标定，原样存取不解析）+ percent 展示；
//!   **投影落 meta.db §3.2 reading_progress**（跨域进度唯一存储，book.db 不建
//!   第二份进度表）——本模块定义 `ReadingProgressStore` 端口 + InMemory 默认
//!   实现，真 meta.db 实现归 app 层后置注入；
//! - 书签/笔记（BOO-04 另一半）：bookmarks kind bookmark/note **本地累积**
//!   （annotations 端点 planned、T-BOO-04 禁造假闭环；position 不透明串原样
//!   存取；id=客户端 UUIDv4 P6；不同步、不入 outbox）；
//! - 排版四旋钮（BOO-12，05 §368）：字号 12~32px / 行距 1.2~2.0 / 边距 0~0.25 /
//!   主题 light/dark/sepia（客户端**视图态**，无写端点；缺省值与
//!   config.example.toml `[book]` 同源）；生效字号 = `clamp(book.font_size ×
//!   [theme].font_scale, 12, 32)`（05 §2.3，行距/边距不乘全局）；F16「仅本书
//!   另设四旋钮」M5 不做——只做全局四旋钮；FM-BOO-12：切换 ≤1s 生效且重排不丢
//!   阅读位置——位置保持归调用方，本模块提供钳制、生效字号与判定；
//! - 翻页导航（BOO-13）：三种触发方式（点屏幕边缘 / 方向键 / 音量键）= app 层
//!   输入面，本模块只提供翻页派生（clamp 首末页）与页码→percent 派生。
//!
//! planned 端点（annotations 4 + bookmarks 3 端点族）：服务端零端点，本模块禁
//! 实现、禁预留死代码，登记归 client/mod.rs 模块头。
//!
//! 范本：hermitix-music src/player.rs（M6-c presign/renew/Guard 插桩族）、
//! hermitix-learn src/review.rs（无依赖 UUIDv4 范式）。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use hermitix_net::download::{self, DownloadPriority, DownloadTask};
use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{BookClient, BookError};
use crate::db::bookmarks::{self, BookmarkRow};
use crate::library::{db_err, normalize_format, validate_id};

// ====== read：presign JSON 直链（非 206 二进制；Range 客户端自理） ======

/// 服务端 presign TTL 缺省口径（T-BOO-02：BookConfig 默认 900s；回包缺省时兜底）。
pub const PRESIGN_TTL_FALLBACK_SECS: i64 = 900;

/// read 回包（盘点 §3 read 行：`{bookId,format,url,expiresInSeconds}`  camelCase 平铺）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadLinkDto {
    pub book_id: String,
    #[serde(default)]
    pub format: String,
    /// S3 presign 直链（**禁入日志**：带签名查询参数）。
    pub url: String,
    #[serde(default = "default_ttl")]
    pub expires_in_seconds: i64,
}

fn default_ttl() -> i64 {
    PRESIGN_TTL_FALLBACK_SECS
}

/// 阅读直链（presign 解析后的域层形态；expires_at_epoch 由取链时刻推算，
/// 供过期判定使用）。
#[derive(Debug, Clone, PartialEq)]
pub struct ReadLink {
    pub book_id: String,
    /// 服务端回包 format（pdf/epub；渲染守卫见 `ensure_renderable`）。
    pub format: String,
    /// S3 presign 直链（**禁入日志**：带签名查询参数）。
    pub url: String,
    pub expires_in_seconds: i64,
    pub expires_at_epoch: i64,
}

/// 当前 Unix epoch 秒（时钟异常兜底 0=当作 1970，过期判定从严）。
pub fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 取阅读直链（GET /api/books/{id}/read；空白 id 本地前置 400 收敛；
/// 书不存在 → BookError::NotFound 由 client 映射，本层透传）。
pub async fn read_link(client: &BookClient, book_id: &str) -> Result<ReadLink, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    let dto: ReadLinkDto = client
        .get(&format!("/api/books/{book_id}/read"), Queue::Interactive)
        .await?;
    Ok(ReadLink {
        book_id: dto.book_id,
        format: dto.format,
        url: dto.url,
        expires_in_seconds: dto.expires_in_seconds,
        expires_at_epoch: now_epoch() + dto.expires_in_seconds,
    })
}

/// 直链过期翻转判定（net::download::needs_renew 透出：到期前 5 分钟预刷即 true）。
pub fn link_needs_renew(link: &ReadLink, now_epoch_secs: i64) -> bool {
    download::needs_renew(link.expires_at_epoch, now_epoch_secs)
}

/// TTL 余量折减下限判定（T-BOO-02）：服务端 presign TTL 可配
/// （BookConfig TTL 可配），客户端不信任「回包即 900s」假设——TTL 低于
/// net 预刷窗口 `PRESIGN_RENEW_LEAD_SECS`（300s）的直链在客户端余量模型下
/// 不可用（连一次预刷窗口都撑不满，下载未启即临期）→ 调用方应重取或显式
/// 失败，禁止按 `PRESIGN_TTL_FALLBACK_SECS` 兜底假设继续。
pub fn link_ttl_unusable(link: &ReadLink) -> bool {
    link.expires_in_seconds < download::PRESIGN_RENEW_LEAD_SECS
}

/// 到期重取决策（阅读中热替换由调用方执行；本模块只出判定，media downloads /
/// music player 同款）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewDecision {
    Keep,
    Refetch,
}

pub fn renew_decision(link: &ReadLink, now_epoch_secs: i64) -> RenewDecision {
    if link_needs_renew(link, now_epoch_secs) {
        RenewDecision::Refetch
    } else {
        RenewDecision::Keep
    }
}

// ====== 离线阅读任务装配（字节只经 net::download::DownloadEngine，B1） ======

/// BOO-25 离线阅读任务装配（read presign 直链字节落 cache/downloads；优先级
/// Background=预取不抢阅读交互；total 缺省由引擎从响应头推断；断点续传服务端无
/// Range 端点——整文件任务交引擎 .part 机制，禁臆造）。
pub fn offline_read_task(link: &ReadLink, dest_path: impl Into<PathBuf>) -> DownloadTask {
    DownloadTask::new(link.url.clone(), dest_path, DownloadPriority::Background)
}

// ====== 格式守卫（渲染范围=DDL CHECK 闭集 pdf/epub；cbz 拒） ======

/// 渲染格式闭集判定（与 library::normalize_format 同一事实来源——DDL CHECK 与
/// 服务端 normalizeFormat 两端同集；trim+小写归一）。
pub fn is_renderable(format: &str) -> bool {
    normalize_format(format).is_some()
}

/// 渲染前置守卫（不支持的格式 → Validation；供 reader 打开链路先行收敛）。
/// cbz 不在 v1（布局稿文字与 DDL 冲突以 DDL 为准，登记待裁）。
pub fn ensure_renderable(format: &str) -> Result<&'static str, BookError> {
    normalize_format(format).ok_or_else(|| {
        BookError::Validation(format!(
            "不支持的渲染格式（仅 pdf/epub）: {}",
            format.trim()
        ))
    })
}

// ====== 阅读进度（BOO-04；GET/PUT 双形态 DTO + 投影端口） ======

/// progress 回包 DTO（盘点 §3 progress 行：**双形态**——无记录时服务端回
/// `{bookId,position:"",percent:0}`（id/userId/updatedAt 缺省）；有记录回实体
/// `{id,userId,bookId,position,percent,updatedAt}`。percent 可空（PUT 入参亦
/// `percent:i32?`）→ Option 承接双形态。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressDto {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    pub book_id: String,
    /// 不透明串（页码/CFI；BOO-G03 无语义标定，原样存取不解析）。
    #[serde(default)]
    pub position: Option<String>,
    #[serde(default)]
    pub percent: Option<i64>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// 阅读进度快照（双形态归一后的展示/投影态：position 缺省空串、percent 缺省 0
/// 并 clamp 0..=100；服务端无记录同形态）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProgressSnapshot {
    /// 不透明串（页码/CFI；BOO-G03 无语义标定）。
    pub position: String,
    /// 展示进度 0..=100。
    pub percent: i64,
}

/// 双形态 DTO → 归一快照（position 空串保持空串；percent 越界钳 0..=100）。
pub fn snapshot_from_dto(dto: &ProgressDto) -> ProgressSnapshot {
    ProgressSnapshot {
        position: dto.position.clone().unwrap_or_default(),
        percent: dto.percent.unwrap_or(0).clamp(0, 100),
    }
}

/// progress ack 回包（盘点 §3 progress PUT 行：`{bookId,saved:true}` 非实体）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressAck {
    pub book_id: String,
    pub saved: bool,
}

/// progress PUT 入参（`{position:str?,percent:i32?}`，BOO-G03 无 cfi/chapter
/// 字段；两者均可空，服务端 upsert 无则 insert 有则 update）。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<i64>,
}

/// 阅读进度投影端口（BOO-04 投影落 meta.db §3.2 reading_progress——跨域进度
/// 唯一存储，book.db 不建第二份表）：trait 抽象 + InMemory 默认实现，真 meta.db
/// 实现归 app 层后置注入（本 crate 零 meta.db 直依赖，端口先行）。
pub trait ReadingProgressStore: Send + Sync {
    /// 读本地投影（无返 None=未读过）。
    fn load(&self, book_id: &str) -> Option<ProgressSnapshot>;
    /// 写本地投影（Err=投影失败，调用方只记日志不阻断主链路）。
    fn save(&self, book_id: &str, position: &str, percent: i64) -> Result<(), String>;
}

/// 默认内存投影（进程生命周期；app 层可注入 meta.db §3.2 真实现替换）。
#[derive(Debug, Default)]
pub struct InMemoryProgressStore {
    inner: Mutex<HashMap<String, ProgressSnapshot>>,
}

impl ReadingProgressStore for InMemoryProgressStore {
    fn load(&self, book_id: &str) -> Option<ProgressSnapshot> {
        self.inner.lock().ok()?.get(book_id).cloned()
    }

    fn save(&self, book_id: &str, position: &str, percent: i64) -> Result<(), String> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| String::from("进度投影锁中毒"))?;
        guard.insert(
            book_id.to_string(),
            ProgressSnapshot {
                position: position.to_string(),
                percent,
            },
        );
        Ok(())
    }
}

/// BOO-04 进度读取（GET /api/books/{id}/progress；双形态归一 ProgressSnapshot）：
/// 在线读服务端并投影 store；传输/404/5xx 类失败回落 store 本地投影（离线续读），
/// 都无 → 零进度默认态（与服务端无记录同形态）；**登录态失效（401 单飞刷新
/// 失败 → Internal 规范文案，或刷成功重试仍 401 → Unauthorized 双通道，判据
/// `is_session_expired`）/ 403 / 参数错（400/422）上抛不吞**。
pub async fn load_progress(
    client: &BookClient,
    store: &dyn ReadingProgressStore,
    book_id: &str,
) -> Result<ProgressSnapshot, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    match client
        .get::<ProgressDto>(
            &format!("/api/books/{book_id}/progress"),
            Queue::Interactive,
        )
        .await
    {
        Ok(dto) => {
            let snap = snapshot_from_dto(&dto);
            // 投影失败不阻断读取（本地投影只是离线兜底）。
            if let Err(e) = store.save(&book_id, &snap.position, snap.percent) {
                eprintln!("[book-reader] progress projection skipped: {e}");
            }
            Ok(snap)
        }
        Err(e) => {
            if e.is_session_expired()
                || matches!(e, BookError::Forbidden | BookError::Validation(_))
            {
                // 登录态失效双通道 / 403 / 参数错：上抛不吞。
                return Err(e);
            }
            if let Some(snap) = store.load(&book_id) {
                // 传输/404/5xx 类失败：回落本地投影（离线续读）。
                return Ok(snap);
            }
            eprintln!("[book-reader] progress refresh skipped: {e}");
            Ok(ProgressSnapshot::default())
        }
    }
}

/// BOO-04 进度保存（PUT /api/books/{id}/progress；ack 非实体回包）：
/// position 不透明串（BOO-G03）/ percent 均可空；percent 边界钳 0..=100 后上行
/// （与读侧 `snapshot_from_dto` 同判据——线值与投影值不分叉，防畸形值到服务端
/// 吃 400）；成功即投影 store（percent 缺省按 0 投影、position 缺省按空串投影）。
pub async fn save_progress(
    client: &BookClient,
    store: &dyn ReadingProgressStore,
    book_id: &str,
    position: Option<&str>,
    percent: Option<i64>,
) -> Result<ProgressAck, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    let percent = percent.map(|p| p.clamp(0, 100));
    let body = ProgressBody {
        position: position.map(str::to_string),
        percent,
    };
    let ack: ProgressAck = client
        .put_json(
            &format!("/api/books/{book_id}/progress"),
            &body,
            Queue::Interactive,
        )
        .await?;
    // 投影 store（保存成功才投影；失败只 log 不阻断）。
    let snap_position = position.unwrap_or("");
    let snap_percent = percent.unwrap_or(0);
    if let Err(e) = store.save(&book_id, snap_position, snap_percent) {
        eprintln!("[book-reader] progress projection skipped: {e}");
    }
    Ok(ack)
}

// ====== 书签/笔记（BOO-04 另一半；bookmarks 本地累积，端点 planned 禁造） ======

/// kind 闭集两值（DB CHECK 同集；越界本地先行拒，同 music lyrics source 口径）。
pub const BOOKMARK_KIND_BOOKMARK: &str = "bookmark";
pub const BOOKMARK_KIND_NOTE: &str = "note";
pub const BOOKMARK_KINDS: [&str; 2] = [BOOKMARK_KIND_BOOKMARK, BOOKMARK_KIND_NOTE];

/// kind 本地闭集校验（与 DB CHECK 同口径；非法源不进库、不上抛 SQL 细节）。
pub fn is_valid_kind(kind: &str) -> bool {
    BOOKMARK_KINDS.contains(&kind)
}

/// 客户端 UUIDv4（P6：bookmarks.id 无服务端 id 可镜像；依赖无关实现同 learn
/// review.rs 范式——std `RandomState`（OS 熵密钥）+ 单调序号派生 122 随机位，
/// 按 RFC 4122 version-4 / variant-0b10 布局格式化；用途仅本地幂等键，
/// 若后续域内引入 uuid crate 可整体替换为零改调用点）。
pub fn new_bookmark_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    // 两次独立 SipHash 输出（RandomState 每实例 OS 随机密钥）各 64 位 = 128 位熵源。
    let entropy = |salt: u64| -> u64 {
        let state = RandomState::new();
        let mut hasher = state.build_hasher();
        hasher.write_u64(salt ^ seq);
        hasher.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        hasher.finish()
    };
    let hi = entropy(0x9E37_79B9_7F4A_7C15) as u128;
    let lo = entropy(0x0123_4567_89AB_CDEF) as u128;
    let mut bits = (hi << 64) | lo;
    // version 4：第 12 个十六进制位（bit 76..79）= 0100。
    bits &= !(0xF_u128 << 76);
    bits |= 4_u128 << 76;
    // variant：bit 62..63 = 0b10。
    bits &= !(0x3_u128 << 62);
    bits |= 0x2_u128 << 62;
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// 新增书签/笔记（本地累积；kind 闭集本地先行校验；position 不透明串原样存取；
/// annotations/bookmarks 端点 planned——T-BOO-04，不同步、不入 outbox）。
/// 返落库行（id=客户端 UUIDv4）。
pub async fn add_bookmark(
    pool: &SqlitePool,
    user_id: &str,
    book_id: &str,
    kind: &str,
    position: Option<&str>,
    note: Option<&str>,
    color: Option<&str>,
) -> Result<BookmarkRow, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    if !is_valid_kind(kind) {
        return Err(BookError::Validation(format!(
            "书签类型 {kind} 不在闭集（bookmark/note）"
        )));
    }
    let row = BookmarkRow {
        id: new_bookmark_id(),
        user_id: user_id.to_string(),
        book_id,
        kind: kind.to_string(),
        position: position.map(str::to_string),
        note: note.map(str::to_string),
        color: color.map(str::to_string),
        deleted_at: None,
        created_at: None,
        updated_at: None,
    };
    bookmarks::upsert_bookmark(pool, &row)
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// 编辑书签/笔记（同 id upsert；本地优先=末次编辑为准；user_id/book_id 保留原行，
/// updated_at 交 DB LWW MAX 自管）。**属主隔离**：仅当 `user_id` 为行属主可编辑；
/// 不存在、非属主或已删（tombstone）→ NotFound（不泄露存在性，同 wants 用户隔离口径；
/// tombstone 行对读口不可见，编辑它会造成「Ok 但不生效」的假象，故一并拒）。
pub async fn edit_bookmark(
    pool: &SqlitePool,
    user_id: &str,
    id: &str,
    kind: &str,
    position: Option<&str>,
    note: Option<&str>,
    color: Option<&str>,
) -> Result<BookmarkRow, BookError> {
    let existing = bookmarks::get_bookmark(pool, id)
        .await
        .map_err(db_err)?
        .filter(|row| row.user_id == user_id && row.deleted_at.is_none())
        .ok_or_else(|| BookError::NotFound(format!("书签不存在: {id}")))?;
    if !is_valid_kind(kind) {
        return Err(BookError::Validation(format!(
            "书签类型 {kind} 不在闭集（bookmark/note）"
        )));
    }
    let mut row = existing;
    row.kind = kind.to_string();
    row.position = position.map(str::to_string);
    row.note = note.map(str::to_string);
    row.color = color.map(str::to_string);
    row.updated_at = None; // LWW 由 DB MAX(excluded, bookmarks) 自管
    bookmarks::upsert_bookmark(pool, &row)
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// 书内书签/笔记读口（排 tombstone；updated_at 倒序）。
pub async fn list_bookmarks_by_book(
    pool: &SqlitePool,
    book_id: &str,
) -> Result<Vec<BookmarkRow>, BookError> {
    bookmarks::list_by_book(pool, book_id).await.map_err(db_err)
}

/// 用户全部书签/笔记读口（排 tombstone；updated_at 倒序）。
pub async fn list_bookmarks_all(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<BookmarkRow>, BookError> {
    bookmarks::list_by_user(pool, user_id).await.map_err(db_err)
}

/// 本地删除书签/笔记（deleted_at tombstone；**属主隔离**：仅属主行可删，非属主/
/// 不存在同返 0 幂等；服务端点落地后随 ADR 一并处理同步与真删）。
pub async fn remove_bookmark(pool: &SqlitePool, user_id: &str, id: &str) -> Result<u64, BookError> {
    bookmarks::soft_delete(pool, user_id, id)
        .await
        .map_err(db_err)
}

// ====== 阅读器四旋钮（BOO-12：05 §368 Aa 面板；客户端视图态，无写端点） ======

/// 正文字号区间（px）——05 §368：12~32 clamp。
pub const FONT_SIZE_MIN_PX: f32 = 12.0;
pub const FONT_SIZE_MAX_PX: f32 = 32.0;
/// 行距区间——05 §368：1.2~2.0。
pub const LINE_HEIGHT_MIN: f32 = 1.2;
pub const LINE_HEIGHT_MAX: f32 = 2.0;
/// 页边距区间（占屏宽比）——05 §368：0~0.25。
pub const MARGIN_RATIO_MIN: f32 = 0.0;
pub const MARGIN_RATIO_MAX: f32 = 0.25;
/// 大字判定阈值（px）——适龄验收：生效字号 ≥18px 判为大字。
pub const LARGE_TEXT_THRESHOLD_PX: f32 = 18.0;

/// 阅读主题三选（05 §368：light/dark/sepia；N 夜间护眼 = dark；sepia = 护眼底色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReaderTheme {
    #[default]
    Light,
    Dark,
    Sepia,
}

impl ReaderTheme {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::Sepia];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "浅色",
            Self::Dark => "深色",
            Self::Sepia => "护眼",
        }
    }

    /// 序列化键名（与 config.example.toml `[book].theme` 小写枚举同源）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Sepia => "sepia",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "sepia" => Some(Self::Sepia),
            _ => None,
        }
    }
}

/// 排版四旋钮（FM-BOO-12：字号/行距/边距/主题；切换 ≤1s 生效且重排不丢阅读
/// 位置——位置保持归调用方。F16「仅本书另设四旋钮」M5 不做：本结构即全局唯一
/// 阅读四旋钮；缺省值与 config.example.toml `[book]` 段同源 16/1.6/0.1/sepia）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Typography {
    /// 正文字号（px）。
    pub font_size: f32,
    /// 行距倍率。
    pub line_height: f32,
    /// 页边距（占屏宽比）。
    pub margin: f32,
    /// 阅读主题（light/dark/sepia）。
    pub theme: ReaderTheme,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            font_size: 16.0,
            line_height: 1.6,
            margin: 0.1,
            theme: ReaderTheme::Sepia,
        }
    }
}

/// 排版钳制（NaN/非有限回落缺省；越界夹区间——05 §368 四区间边界字面值）。
/// 纯函数可单测。
pub fn normalize_typography(mut t: Typography) -> Typography {
    let d = Typography::default();
    if !t.font_size.is_finite() {
        t.font_size = d.font_size;
    }
    t.font_size = t.font_size.clamp(FONT_SIZE_MIN_PX, FONT_SIZE_MAX_PX);
    if !t.line_height.is_finite() {
        t.line_height = d.line_height;
    }
    t.line_height = t.line_height.clamp(LINE_HEIGHT_MIN, LINE_HEIGHT_MAX);
    if !t.margin.is_finite() {
        t.margin = d.margin;
    }
    t.margin = t.margin.clamp(MARGIN_RATIO_MIN, MARGIN_RATIO_MAX);
    t
}

/// 生效字号（05 §2.3 阅读器继承行：`clamp(book.font_size × font_scale, 12, 32)`；
/// **行距/边距不乘** font_scale。全局 font_scale 取 `[theme].font_scale`
/// （hermitix-core ConfigStore 四档 0.9/1.0/1.25/1.5；本 crate 零 core 依赖，
/// 由调用方把 `FontScale::value()` 数值传入）。font_scale 非正/非有限按 1.0 计。
pub fn effective_font_size(t: &Typography, font_scale: f32) -> f32 {
    let scale = if font_scale.is_finite() && font_scale > 0.0 {
        font_scale
    } else {
        1.0
    };
    (t.font_size * scale).clamp(FONT_SIZE_MIN_PX, FONT_SIZE_MAX_PX)
}

/// FM-BOO-12 大字判定：生效字号（已叠全局 font_scale）≥18px 判为大字。
pub fn is_large_text(t: &Typography, font_scale: f32) -> bool {
    effective_font_size(t, font_scale) >= LARGE_TEXT_THRESHOLD_PX
}

// ====== 翻页导航（BOO-13：三种触发=app 层输入面，本模块只做派生） ======

/// 翻页方向（点屏幕边缘 / 方向键 / 音量键三种触发在 app 层归一后传入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageTurn {
    Prev,
    Next,
}

/// 阅读位置（页码 + 总页数；position 不透明串由进度快照另行承载，BOO-G03）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingPosition {
    pub book_id: String,
    /// 当前页（1 起）。
    pub page: i64,
    /// 总页数（None=未探测/流式文档，不钳上界）。
    pub total_pages: Option<i64>,
}

/// 翻页派生（clamp：首页不前翻、末页不后翻；total 未知=不钳上界）。
/// 页码算术饱和（i64::MIN/MAX 极端态不溢出：本地态损坏时回绕页号会顺带污染
/// percent 派生，与 page_percent 的 i128 硬化同族）。
pub fn turn_page(pos: &ReadingPosition, turn: PageTurn) -> ReadingPosition {
    let mut next = pos.clone();
    next.page = match turn {
        PageTurn::Prev => pos.page.saturating_sub(1).max(1),
        PageTurn::Next => match pos.total_pages {
            Some(total) if total >= 1 => pos.page.saturating_add(1).min(total),
            _ => pos.page.saturating_add(1),
        },
    };
    next
}

/// 页码 → percent 派生（total 缺失或无效应 0；percent=page/total 整百下取，
/// clamp 0..=100；供进度上报与进度条展示）。i128 中间计算防大页数乘法溢出。
pub fn page_percent(pos: &ReadingPosition) -> i64 {
    match pos.total_pages {
        Some(total) if total > 0 && pos.page > 0 => {
            let page = pos.page.min(total) as i128;
            ((page * 100 / total as i128) as i64).clamp(0, 100)
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use hermitix_net::UserInfo;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    async fn logged_client(server: &mockito::Server) -> BookClient {
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        client
            .tokens()
            .apply(
                String::from("at-test"),
                Some(String::from("rt-test")),
                3600,
                Some(UserInfo {
                    user_id: String::from("u1"),
                    username: String::from("tester"),
                    ..Default::default()
                }),
            )
            .await;
        client
    }

    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-book","data":data}).to_string()
    }

    fn err_envelope(code: &str, message: &str) -> String {
        serde_json::json!({"code":code,"message":message,"traceId":"t-book-err"}).to_string()
    }

    fn sample_link() -> ReadLink {
        ReadLink {
            book_id: "b1".into(),
            format: "epub".into(),
            url: "https://s3.example.com/books/b1.epub?X-Amz-Signature=abc".into(),
            expires_in_seconds: 900,
            expires_at_epoch: 10_000,
        }
    }

    // ====== presign 直链族 ======

    /// read presign JSON 契约回归：GET /api/books/{id}/read → {bookId,format,url,
    /// expiresInSeconds}；epoch=取链时刻+TTL；空白 id 本地前置拒不发请求。
    #[tokio::test]
    async fn read_link_fetches_presign_and_computes_expiry() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/b1/read")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "bookId":"b1","format":"epub",
                "url":"https://s3.example.com/books/b1.epub?X-Amz-Signature=abc",
                "expiresInSeconds":900
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let before = now_epoch();
        let link = read_link(&client, "b1").await.unwrap();
        assert_eq!(link.book_id, "b1");
        assert_eq!(link.format, "epub");
        assert_eq!(link.expires_in_seconds, 900, "TTL 900s（T-BOO-02）");
        assert!(link.expires_at_epoch >= before + 900, "epoch=取链时刻+TTL");
        assert!(link.expires_at_epoch <= before + 902);
        m.assert_async().await;

        // 空白 id 前置拒（零 mock：若发请求必不匹配 expect(1)）。
        let server2 = mockito::Server::new_async().await;
        let client2 = logged_client(&server2).await;
        assert!(matches!(
            read_link(&client2, "   ").await,
            Err(BookError::Validation(_))
        ));
    }

    /// T-BOO-02 余量折减下限：TTL 低于预刷窗口（net PRESIGN_RENEW_LEAD_SECS
    /// 300s）判不可用；达到/超过窗口可用（边界含 300s）。服务端 TTL 可配，
    /// 客户端禁止按 900s 兜底假设继续。
    #[test]
    fn link_ttl_unusable_respects_renew_lead() {
        let usable = |ttl: i64| ReadLink {
            book_id: "b1".into(),
            format: "epub".into(),
            url: String::new(),
            expires_in_seconds: ttl,
            expires_at_epoch: 10_000,
        };
        assert!(!link_ttl_unusable(&usable(900)), "缺省 900s 可用");
        assert!(!link_ttl_unusable(&usable(300)), "边界=预刷窗口可用");
        assert!(link_ttl_unusable(&usable(299)), "低于窗口不可用");
        assert!(link_ttl_unusable(&usable(0)), "零 TTL 不可用");
    }

    /// read 404 → NotFound 透传（书不存在；调用方据此空态提示）。
    #[tokio::test]
    async fn read_link_not_found_propagates() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/ghost/read")
            .with_status(404)
            .with_header("content-type", "application/json")
            .with_body(err_envelope("NOT_FOUND", "书不存在: ghost"))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let err = read_link(&client, "ghost").await.expect_err("不存在应上抛");
        assert!(matches!(err, BookError::NotFound(_)), "实际: {err:?}");
        m.assert_async().await;
    }

    /// TTL 缺省兜底 900s（回包不带 expiresInSeconds 时 PRESIGN_TTL_FALLBACK 兜底）。
    #[tokio::test]
    async fn read_link_defaults_ttl_when_absent() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/b2/read")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "bookId":"b2","format":"pdf",
                "url":"https://s3.example.com/books/b2.pdf?sig=x"
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let link = read_link(&client, "b2").await.unwrap();
        assert_eq!(link.expires_in_seconds, PRESIGN_TTL_FALLBACK_SECS);
        m.assert_async().await;
    }

    /// renew 决策：300s 预刷窗内 Keep、窗外/过期 Refetch（music player 同款口径）。
    #[test]
    fn renew_decision_flips_inside_lead_window() {
        let link = sample_link();
        assert!(!link_needs_renew(&link, 9_000));
        assert!(!link_needs_renew(&link, 9_699));
        assert!(link_needs_renew(&link, 9_700));
        assert_eq!(renew_decision(&link, 9_000), RenewDecision::Keep);
        assert_eq!(renew_decision(&link, 9_699), RenewDecision::Keep);
        assert_eq!(renew_decision(&link, 9_700), RenewDecision::Refetch);
        assert_eq!(renew_decision(&link, 12_000), RenewDecision::Refetch);
    }

    /// 离线阅读任务装配：url/落盘路径/Background 优先级/total 缺省（交引擎推断）。
    #[test]
    fn offline_read_task_assembles_for_net_engine() {
        let link = sample_link();
        let task = offline_read_task(&link, "cache/downloads/b1.epub");
        assert_eq!(task.url, link.url);
        assert_eq!(task.dest_path, PathBuf::from("cache/downloads/b1.epub"));
        assert_eq!(task.priority, DownloadPriority::Background);
        assert!(task.total_bytes.is_none(), "total 缺省由引擎推断");
    }

    // ====== 格式守卫族 ======

    /// 渲染闭集：pdf/epub（含大小写/空白归一）放行；cbz/txt 拒（以 DDL 为准，
    /// 布局稿 CBZ 文字登记待裁）。
    #[test]
    fn render_format_guard_closed_set() {
        assert!(is_renderable("pdf"));
        assert!(is_renderable("EPUB"));
        assert!(is_renderable(" epub "));
        assert!(!is_renderable("cbz"), "cbz 不在 DDL 闭集（待裁）");
        assert!(!is_renderable("txt"));
        assert_eq!(ensure_renderable("PDF").unwrap(), "pdf");
        assert!(
            matches!(ensure_renderable("cbz"), Err(BookError::Validation(ref m)) if m.contains("不支持的渲染格式")),
            "cbz 拒渲染并提示"
        );
    }

    // ====== 进度双形态 DTO 族 ======

    /// 双形态归一：无记录默认态（position 空串、percent 0）+ 有记录实体
    /// （id/userId/updatedAt 带出）+ percent 越界钳 0..=100 + null percent 兜底 0。
    #[test]
    fn snapshot_from_dto_handles_both_forms() {
        let default_form: ProgressDto = serde_json::from_value(serde_json::json!({
            "bookId":"b1","position":"","percent":0
        }))
        .unwrap();
        assert_eq!(
            snapshot_from_dto(&default_form),
            ProgressSnapshot::default()
        );
        let full: ProgressDto = serde_json::from_value(serde_json::json!({
            "id":"p1","userId":"u1","bookId":"b1","position":"epubcfi(/2/4/10)",
            "percent":42,"updatedAt":"2026-11-29T10:00:00.000Z"
        }))
        .unwrap();
        assert_eq!(full.id.as_deref(), Some("p1"));
        let snap = snapshot_from_dto(&full);
        assert_eq!(snap.position, "epubcfi(/2/4/10)", "不透明串原样");
        assert_eq!(snap.percent, 42);
        let over: ProgressDto = serde_json::from_value(serde_json::json!({
            "bookId":"b1","position":"p9","percent":150
        }))
        .unwrap();
        assert_eq!(snapshot_from_dto(&over).percent, 100, "越界钳制");
        let null_pct: ProgressDto = serde_json::from_value(serde_json::json!({
            "bookId":"b1","position":"p1","percent":null
        }))
        .unwrap();
        assert_eq!(snapshot_from_dto(&null_pct).percent, 0, "null 兜底 0");
    }

    /// 进度读取：在线 GET → 归一快照 + 投影 store；空白 id 前置拒。
    #[tokio::test]
    async fn load_progress_online_projects_snapshot() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/b1/progress")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "id":"p1","userId":"u1","bookId":"b1","position":"epubcfi(/2/4/10)",
                "percent":42,"updatedAt":"2026-11-29T10:00:00.000Z"
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let store = InMemoryProgressStore::default();
        let snap = load_progress(&client, &store, "b1").await.unwrap();
        assert_eq!(snap.percent, 42);
        assert_eq!(snap.position, "epubcfi(/2/4/10)");
        assert_eq!(store.load("b1"), Some(snap), "在线读即投影");
        m.assert_async().await;
    }

    /// 进度读取离线兜底：store 有投影 → 照出；store 空 → 零进度默认态
    /// （与服务端无记录同形态，不抛错）。
    #[tokio::test]
    async fn load_progress_offline_falls_back_then_defaults() {
        let server = mockito::Server::new_async().await; // 零 mock：GET 必失败
        let client = logged_client(&server).await;
        let store = InMemoryProgressStore::default();
        store.save("b1", "p42", 55).unwrap();
        let snap = load_progress(&client, &store, "b1").await.unwrap();
        assert_eq!((snap.position.as_str(), snap.percent), ("p42", 55));
        // store 空 + 离线 → 零进度默认（不抛错）。
        let snap2 = load_progress(&client, &store, "b9").await.unwrap();
        assert_eq!(snap2, ProgressSnapshot::default());
    }

    /// 进度读取登录态失效上抛（401 触发单飞刷新、刷新端点未 mock → 刷新失败 →
    /// Internal 规范文案通道；不吞不回落默认态）。
    #[tokio::test]
    async fn load_progress_session_expired_propagates() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/b1/progress")
            .with_status(401)
            .with_header("content-type", "application/json")
            .with_body(err_envelope("UNAUTHORIZED", "登录已过期"))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let store = InMemoryProgressStore::default();
        store.save("b1", "p42", 55).unwrap();
        let err = load_progress(&client, &store, "b1")
            .await
            .expect_err("401 应上抛，禁回落本地投影");
        assert!(err.is_session_expired(), "应落登录态失效通道: {err:?}");
        m.assert_async().await;
    }

    /// 进度保存：PUT {position,percent} → ack {bookId,saved:true} + 投影 store。
    #[tokio::test]
    async fn save_progress_puts_and_projects() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("PUT", "/api/books/b1/progress")
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "position":"chap-3","percent":42
            })))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({"bookId":"b1","saved":true})))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let store = InMemoryProgressStore::default();
        let ack = save_progress(&client, &store, "b1", Some("chap-3"), Some(42))
            .await
            .unwrap();
        assert!(ack.saved);
        assert_eq!(ack.book_id, "b1");
        assert_eq!(
            store.load("b1"),
            Some(ProgressSnapshot {
                position: "chap-3".into(),
                percent: 42
            }),
            "保存成功即投影"
        );
        m.assert_async().await;
    }

    /// 进度保存可空形态：position 缺省不序列化（skip_serializing_if）→ 体只含
    /// percent；store 投影 position 空串兜底。
    #[tokio::test]
    async fn save_progress_omits_null_position() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("PUT", "/api/books/b1/progress")
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "percent":7
            })))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({"bookId":"b1","saved":true})))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let store = InMemoryProgressStore::default();
        let ack = save_progress(&client, &store, "b1", None, Some(7))
            .await
            .unwrap();
        assert!(ack.saved);
        assert_eq!(
            store.load("b1"),
            Some(ProgressSnapshot {
                position: String::new(),
                percent: 7
            }),
            "position 缺省按空串投影"
        );
        m.assert_async().await;
    }

    /// 越界 percent 上行即钳 0..=100（读写同判据；线值与投影不分叉）。
    #[tokio::test]
    async fn save_progress_clamps_out_of_range_percent() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("PUT", "/api/books/b1/progress")
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "percent":100
            })))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({"bookId":"b1","saved":true})))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let store = InMemoryProgressStore::default();
        save_progress(&client, &store, "b1", None, Some(250))
            .await
            .unwrap();
        assert_eq!(
            store.load("b1").map(|s| s.percent),
            Some(100),
            "投影与线值同为钳后值"
        );
        m.assert_async().await;
    }

    // ====== 书签/笔记本地累积族 ======

    /// UUIDv4 形态：36 字符、version 4 半字节、variant 0b10、两次不同。
    #[test]
    fn new_bookmark_id_is_rfc4122_v4_shape() {
        let id = new_bookmark_id();
        assert_eq!(id.len(), 36);
        let hex: String = id.chars().filter(|c| *c != '-').collect();
        assert_eq!(hex.len(), 32);
        assert_eq!(&hex[12..13], "4", "version 4");
        assert!(
            matches!(&hex[16..17], "8" | "9" | "a" | "b"),
            "variant 0b10，实际 {id}"
        );
        assert_ne!(new_bookmark_id(), new_bookmark_id(), "序号派生不重复");
    }

    /// 书签/笔记全链：kind 闭集拒 + 新增（position 不透明串原样）+ 编辑（note
    /// 覆写、kind 转换）+ 属主隔离（非属主编辑 NotFound / 删除 0）+ list 双读口
    /// + 软删 tombstone（列表排除、幂等）+ 编辑不存在 → NotFound + 空白 book id
    /// 前置拒。
    #[tokio::test]
    async fn bookmark_crud_local_accumulation() {
        let p = pool().await;
        // kind 越界本地先行拒（DB CHECK 同集，本地省一次必败写）。
        assert!(matches!(
            add_bookmark(&p, "u1", "b1", "highlight", None, None, None).await,
            Err(BookError::Validation(ref m)) if m.contains("闭集")
        ));
        // 空白 book id 前置拒。
        assert!(matches!(
            add_bookmark(&p, "u1", "  ", "bookmark", None, None, None).await,
            Err(BookError::Validation(_))
        ));
        // 新增（position 不透明串原样存取，BOO-G03 不解析）。
        let m1 = add_bookmark(
            &p,
            "u1",
            "b1",
            BOOKMARK_KIND_BOOKMARK,
            Some("epubcfi(/2/4/10)"),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(m1.kind, "bookmark");
        assert_eq!(m1.position.as_deref(), Some("epubcfi(/2/4/10)"));
        assert_eq!(m1.id.len(), 36, "客户端 UUIDv4（P6）");
        assert!(is_valid_kind(BOOKMARK_KIND_NOTE) && !is_valid_kind("highlight"));
        // 编辑：kind 转换 + note 正文 + color（本地优先=末次编辑为准）。
        let edited = edit_bookmark(
            &p,
            "u1",
            &m1.id,
            BOOKMARK_KIND_NOTE,
            Some("p20"),
            Some("划线：夜行"),
            Some("#ffcc00"),
        )
        .await
        .unwrap();
        assert_eq!(edited.kind, "note");
        assert_eq!(edited.note.as_deref(), Some("划线：夜行"));
        assert_eq!(edited.color.as_deref(), Some("#ffcc00"));
        assert_eq!(edited.position.as_deref(), Some("p20"));
        // list 双读口（用户隔离）。
        let in_b1 = list_bookmarks_by_book(&p, "b1").await.unwrap();
        assert_eq!(in_b1.len(), 1);
        assert_eq!(in_b1[0].id, m1.id);
        assert_eq!(list_bookmarks_all(&p, "u1").await.unwrap().len(), 1);
        assert!(list_bookmarks_all(&p, "u2").await.unwrap().is_empty());
        // 编辑不存在 → NotFound；**非属主编辑同样 NotFound**（不泄露存在性）。
        assert!(matches!(
            edit_bookmark(&p, "u1", "ghost-id", BOOKMARK_KIND_NOTE, None, None, None).await,
            Err(BookError::NotFound(_))
        ));
        assert!(matches!(
            edit_bookmark(&p, "u2", &m1.id, BOOKMARK_KIND_NOTE, None, None, None).await,
            Err(BookError::NotFound(_))
        ));
        // 非属主删除不得命中（幂等 0，他人行不动）。
        assert_eq!(remove_bookmark(&p, "u2", &m1.id).await.unwrap(), 0);
        // 软删 tombstone：列表排除 + 幂等（get 仍可见，仓储层兜底）。
        assert_eq!(remove_bookmark(&p, "u1", &m1.id).await.unwrap(), 1);
        assert_eq!(
            remove_bookmark(&p, "u1", &m1.id).await.unwrap(),
            0,
            "重复删幂等"
        );
        assert!(list_bookmarks_by_book(&p, "b1").await.unwrap().is_empty());
        // tombstone 行编辑同拒（Ok 但不生效的假象 → NotFound）。
        assert!(matches!(
            edit_bookmark(&p, "u1", &m1.id, BOOKMARK_KIND_NOTE, None, None, None).await,
            Err(BookError::NotFound(_))
        ));
        assert_eq!(crate::db::quick_check(&p).await.unwrap(), "ok");
    }

    // ====== 排版四旋钮族（BOO-12，05 §368） ======

    /// 钳制 + 生效字号叠加 + 大字判据 + JSON 持久化形态（视图态本地保持，无写端点）。
    #[test]
    fn typography_clamp_large_text_and_json() {
        let d = Typography::default();
        assert_eq!(
            (d.font_size, d.line_height, d.margin, d.theme),
            (16.0, 1.6, 0.1, ReaderTheme::Sepia),
            "缺省与 config.example.toml [book] 同源"
        );
        // 生效字号 = clamp(font_size × font_scale, 12, 32)；默认 16 × 1.0 不算大字。
        assert!(!is_large_text(&d, 1.0), "16px 不算大字");
        assert!(is_large_text(&d, 1.5), "16×1.5=24px 算大字");
        assert!(
            is_large_text(
                &Typography {
                    font_size: 18.0,
                    ..d
                },
                1.0
            ),
            "18px 即阈值"
        );
        // 钳位：40px→32；极小→12；font_scale 0.9 压低仍守住下界 12。
        assert_eq!(
            effective_font_size(
                &Typography {
                    font_size: 40.0,
                    ..d
                },
                2.0
            ),
            32.0
        );
        assert_eq!(
            effective_font_size(
                &Typography {
                    font_size: 4.0,
                    ..d
                },
                0.9
            ),
            12.0
        );
        // font_scale 非正/非有限按 1.0。
        assert_eq!(effective_font_size(&d, 0.0), 16.0);
        assert_eq!(effective_font_size(&d, f32::NAN), 16.0);
        let clamped = normalize_typography(Typography {
            font_size: 99.0,
            line_height: 0.1,
            margin: 9.0,
            theme: ReaderTheme::Dark,
        });
        assert_eq!(clamped.font_size, 32.0, "字号钳 12..32");
        assert_eq!(clamped.line_height, 1.2, "行距钳 1.2..2.0");
        assert_eq!(clamped.margin, 0.25, "边距钳 0..0.25");
        assert_eq!(clamped.theme, ReaderTheme::Dark, "主题原样");
        let nonfinite = normalize_typography(Typography {
            font_size: f32::NAN,
            line_height: f32::INFINITY,
            margin: f32::NAN,
            theme: ReaderTheme::Light,
        });
        assert_eq!(nonfinite.font_size, 16.0, "NaN 回落缺省");
        assert_eq!(nonfinite.line_height, 1.6, "非有限回落缺省");
        assert_eq!(nonfinite.margin, 0.1, "NaN 回落缺省");
        // JSON roundtrip（camelCase + theme 小写枚举；app 层视图态持久化形态）。
        let json = serde_json::to_string(&Typography {
            font_size: 24.0,
            line_height: 1.8,
            margin: 0.12,
            theme: ReaderTheme::Dark,
        })
        .unwrap();
        assert!(json.contains("\"fontSize\":24.0"), "实际 {json}");
        assert!(json.contains("\"theme\":\"dark\""), "实际 {json}");
        let back: Typography = serde_json::from_str(&json).unwrap();
        assert_eq!(back.font_size, 24.0);
        assert_eq!(back.theme, ReaderTheme::Dark);
        // ReaderTheme 解析（config [book].theme 同源枚举）。
        assert_eq!(ReaderTheme::parse("sepia"), Some(ReaderTheme::Sepia));
        assert_eq!(ReaderTheme::parse(" Dark "), Some(ReaderTheme::Dark));
        assert_eq!(ReaderTheme::parse("ocean"), None);
    }

    // ====== 翻页导航族（BOO-13） ======

    /// 翻页 clamp（首页不前翻/末页不后翻/total 未知不钳上界）+ 页码→percent 派生。
    #[test]
    fn turn_page_clamps_and_page_percent_derives() {
        let first = ReadingPosition {
            book_id: "b1".into(),
            page: 1,
            total_pages: Some(10),
        };
        assert_eq!(turn_page(&first, PageTurn::Prev).page, 1, "首页不前翻");
        assert_eq!(turn_page(&first, PageTurn::Next).page, 2);
        let last = ReadingPosition {
            book_id: "b1".into(),
            page: 10,
            total_pages: Some(10),
        };
        assert_eq!(turn_page(&last, PageTurn::Next).page, 10, "末页不后翻");
        assert_eq!(turn_page(&last, PageTurn::Prev).page, 9);
        let open = ReadingPosition {
            book_id: "b1".into(),
            page: 3,
            total_pages: None,
        };
        assert_eq!(turn_page(&open, PageTurn::Next).page, 4, "总页未知不钳上界");
        assert_eq!(
            page_percent(&ReadingPosition {
                book_id: "b1".into(),
                page: 3,
                total_pages: Some(10)
            }),
            30
        );
        assert_eq!(page_percent(&last), 100, "末页=100%");
        assert_eq!(page_percent(&open), 0, "total 缺失兜底 0");
        // 大页数不溢出（i128 中间计算；i64 直乘会在 debug 下 panic）。
        let huge = ReadingPosition {
            book_id: "b1".into(),
            page: i64::MAX / 2,
            total_pages: Some(i64::MAX / 2),
        };
        assert_eq!(page_percent(&huge), 100);
        assert_eq!(
            page_percent(&ReadingPosition {
                book_id: "b1".into(),
                page: 0,
                total_pages: Some(10)
            }),
            0,
            "page 0 兜底 0"
        );
        assert_eq!(
            page_percent(&ReadingPosition {
                book_id: "b1".into(),
                page: 5,
                total_pages: Some(0)
            }),
            0,
            "total 0 兜底 0（禁除零）"
        );
        // 极端页号饱和：MIN 不前翻回绕、MAX 不溢出（本地态损坏的防御口径）。
        let min_page = ReadingPosition {
            book_id: "b1".into(),
            page: i64::MIN,
            total_pages: None,
        };
        assert_eq!(turn_page(&min_page, PageTurn::Prev).page, 1);
        assert_eq!(turn_page(&min_page, PageTurn::Next).page, i64::MIN + 1);
        let max_page = ReadingPosition {
            book_id: "b1".into(),
            page: i64::MAX,
            total_pages: None,
        };
        assert_eq!(turn_page(&max_page, PageTurn::Next).page, i64::MAX);
    }
}
