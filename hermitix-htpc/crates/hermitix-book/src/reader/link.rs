// book reader link (rule-22 split)
#[allow(unused_imports)]
use crate::client::{BookClient, BookError};
#[allow(unused_imports)]
use crate::library::{db_err, normalize_format, validate_id};
#[allow(unused_imports)]
use hermitix_net::download::{self, DownloadPriority, DownloadTask};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use std::path::PathBuf;
#[allow(unused_imports)]
use std::time::{SystemTime, UNIX_EPOCH};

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
