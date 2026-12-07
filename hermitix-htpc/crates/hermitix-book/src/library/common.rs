// book library common (rule-22 split)
#[allow(unused_imports)]
use crate::client::BookClient;
#[allow(unused_imports)]
use crate::client::BookError;
#[allow(unused_imports)]
use crate::library::dto::BookDto;
#[allow(unused_imports)]
use hermitix_net::UserInfo;
#[allow(unused_imports)]
use std::path::Path;

/// db 错误 → BookError（DB 层失败归一 Internal，透传原文供排障；learn/vision/music
/// 同口径）。
pub fn db_err(e: sqlx::Error) -> BookError {
    BookError::Internal(format!("book db: {e}"))
}

/// 当前登录用户 id（TokenStore 快照=user_id 来源；未登录 → Validation，不透出网络细节）。
pub async fn current_user_id(client: &BookClient) -> Result<String, BookError> {
    client
        .tokens()
        .user()
        .await
        .map(|u: UserInfo| u.user_id)
        .ok_or_else(|| BookError::Validation(String::from("未登录，无法确定用户")))
}

/// 路径 id 本地前置校验（空白 id 服务端 400，盘点 §3；客户端先行收敛省一次必败往返）。
pub fn validate_id(id: &str, what: &str) -> Result<String, BookError> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(BookError::Validation(format!("{what} id 不能为空")));
    }
    Ok(trimmed.to_string())
}

// ====== 上传本地预检（D-BOO-02 客户端纠偏 + 服务端口径客户端先行收敛） ======

/// 上传体积上限 100MB（契约=盘点 §3 upload 行；服务端 uploadMaxBytes 默认同值，
/// BookConfig.java 实证）。超限由服务端 400/422，客户端先行收敛省白读。
pub const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

/// 上传格式闭集两值（服务端 `normalizeFormat` 逐字同款；DB CHECK 同集；**无 cbz**，
/// 布局稿 CBZ 文字与 DDL 冲突以 DDL 为准，登记待裁）。
pub const UPLOAD_FORMATS: [&str; 2] = ["pdf", "epub"];

/// 书架滚动翻页步长（服务端 clamp 1..500 内取 100；music M6-c SEARCH_PAGE_LIMIT
/// 同值口径；响应无 total → 满批续翻/短批终止）。
pub const SHELF_PAGE_LIMIT: i64 = 100;

/// 本地快照整读上限（clamp 上限 500；镜像已滚动全量刷新，UI 深翻页走
/// `search_shelf_local` limit/offset）。
pub const LOCAL_SNAPSHOT_LIMIT: i64 = 500;

/// 409 文案兜底（D-BOO-02：服务端 dedup 全局查询跨用户误 409 → 客户端文案统一出口）。
pub const UPLOAD_CONFLICT_HINT: &str = "同名同大小的书籍已存在，请重命名或换格式重试";

/// 本地先行拒绝原因（文案禁带 file_path：只含题名/格式/字节数，§9 纪律）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalReject {
    /// 题名空白（服务端 requireNonBlank(title) → 400）。
    BlankTitle,
    /// 格式越界（仅 pdf/epub；DB CHECK 与服务端 normalizeFormat 同集）。
    BadFormat(String),
    /// 空文件（服务端「请求体为空」400 / 422 同语义）。
    EmptyFile,
    /// 超 100MB 上限（服务端 VALIDATION 422 同语义）。
    TooLarge(u64),
}

impl std::fmt::Display for LocalReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LocalReject::BlankTitle => write!(f, "书籍题名不能为空"),
            LocalReject::BadFormat(fmt) => write!(f, "不支持的书籍格式（仅 pdf/epub）: {fmt}"),
            LocalReject::EmptyFile => write!(f, "书籍文件为空"),
            LocalReject::TooLarge(len) => {
                write!(f, "书籍文件超过 100MB 上限（{len} 字节）")
            }
        }
    }
}

/// 格式归一（trim + 小写 → pdf/epub 两值；越界返 None。服务端 normalizeFormat
/// 逐字同款，客户端先行收敛省必败往返）。
pub fn normalize_format(format: &str) -> Option<&'static str> {
    let s = format.trim().to_ascii_lowercase();
    UPLOAD_FORMATS.into_iter().find(|f| *f == s.as_str())
}

/// 上传前本地预检（None=放行）：题名非空、格式闭集 pdf/epub、体积 (0, MAX]。
/// size_bytes=None 表示取不到 metadata（体积项放行；P1-2 流式化后无读后兜底，
/// 空文件/超限的 metadata 不可得边角由服务端「请求体为空」400/422 收敛）。
pub fn local_precheck(title: &str, format: &str, size_bytes: Option<u64>) -> Option<LocalReject> {
    if title.trim().is_empty() {
        return Some(LocalReject::BlankTitle);
    }
    if normalize_format(format).is_none() {
        return Some(LocalReject::BadFormat(format.trim().to_string()));
    }
    if let Some(len) = size_bytes {
        if len == 0 {
            return Some(LocalReject::EmptyFile);
        }
        if len > MAX_UPLOAD_BYTES {
            return Some(LocalReject::TooLarge(len));
        }
    }
    None
}

// ====== DTO（wire=camelCase 平铺；业务层自备 serde，client 层不识实体） ======
