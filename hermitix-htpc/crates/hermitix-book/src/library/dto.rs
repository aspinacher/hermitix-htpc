// book library DTO (rule-22 split)
#[allow(unused_imports)]
use serde::Deserialize;

/// Book 实体 DTO（盘点 §3 upload/shelf/getBook 行：camelCase 八字段
/// `{id,userId,title,author,format,objectKey,fileSize,createdAt}`；
/// `updatedAt` 服务端 Book 实体不带（db 镜像 LWW 由 DB TXT_NOW 自管））。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookDto {
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    pub title: String,
    /// 可空（服务端 author 参数可空、实体可空；空串归一 None 见 `book_from_dto`）。
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub object_key: String,
    #[serde(default)]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// shelf 回包（`{items:[Book…],limit,offset}` **无 total**，T-BOO-05）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct BookListDto {
    #[serde(default)]
    pub items: Vec<BookDto>,
    #[serde(default)]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

// ====== DTO → 镜像行（本地不回滚语义，同 vision/music to_row 家族口径） ======
