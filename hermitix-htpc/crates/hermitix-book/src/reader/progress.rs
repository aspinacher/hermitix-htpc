// book reader progress (rule-22 split)
#[allow(unused_imports)]
use crate::client::{BookClient, BookError};
#[allow(unused_imports)]
use crate::library::db_err;
#[allow(unused_imports)]
use crate::library::validate_id;
#[allow(unused_imports)]
use hermitix_net::download::{self, DownloadPriority, DownloadTask};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::sync::Mutex;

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
