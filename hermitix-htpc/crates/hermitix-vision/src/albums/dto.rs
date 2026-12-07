// vision albums DTO (rule-22 split)
use crate::client::VisionError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// sqlx 错误 → VisionError（DB 层失败归一 Internal，透传原文供排障；同 media library.rs 范本）。
pub fn db_err(e: sqlx::Error) -> VisionError {
    VisionError::Internal(e.to_string())
}

/// albums POST 契约：name ≤255 字符（盘点 §3 albums POST 行）。
pub const ALBUM_NAME_MAX_LEN: usize = 255;

/// D-VIS-02 删库二次提示文案版本（UI 提示文案变更时递增；旧确认票据显式失效，
/// 防调用点持旧版文案票据静默过关）。注意：确认门只是**操作前确认加强**，
/// **不替代数据恢复**（服务端 DB 级联硬删无恢复路径，D-VIS-02）。
pub const GALLERY_DELETE_NOTICE_VERSION: u32 = 1;

/// albums GET 实体（Album{id,userId,name,createdAt,photoCount}，camelCase 平铺）。
/// DTO 双轨：rename_all camelCase + 逐字段 alias 同收 snake_case（盘点列口径）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDto {
    pub id: String,
    #[serde(default, alias = "user_id")]
    pub user_id: Option<String>,
    pub name: String,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
    #[serde(default, alias = "photo_count")]
    pub photo_count: Option<i64>,
}

/// albums/{id}/photos GET 实体（List<Photo>：album_photo JOIN 全量；D-VIS-03 已修复=SEC-01 属主 403）。
/// Photo 实体列集=盘点 §3 photos GET 行（camelCase + snake alias 双收）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPhotoDto {
    pub id: String,
    #[serde(default, alias = "user_id")]
    pub user_id: Option<String>,
    #[serde(default, alias = "object_key")]
    pub object_key: Option<String>,
    #[serde(default, alias = "file_size")]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default, alias = "taken_at")]
    pub taken_at: Option<String>,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
    #[serde(default, alias = "thumb_key")]
    pub thumb_key: Option<String>,
    #[serde(default, alias = "gallery_id")]
    pub gallery_id: Option<String>,
    #[serde(default, alias = "content_hash")]
    pub content_hash: Option<String>,
    /// 服务端聚合列，禁作过滤键（03 §4.2 实证；真过滤走 db photo_categories/photo_tags）。
    #[serde(default, alias = "categories_csv")]
    pub categories_csv: Option<String>,
    #[serde(default, alias = "tags_csv")]
    pub tags_csv: Option<String>,
    #[serde(default, alias = "anno_count")]
    pub anno_count: Option<i64>,
}

/// albums/{id}/photos POST 回包 `{albumId,photoId,alreadyLinked}`（uk 唯一索引+预查幂等）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPhotoLinkDto {
    #[serde(alias = "album_id")]
    pub album_id: String,
    #[serde(alias = "photo_id")]
    pub photo_id: String,
    #[serde(default, alias = "already_linked")]
    pub already_linked: bool,
}

/// galleries GET 实体（Gallery{id,ownerId,name,prefix,createdAt,myRole}；prefix=物理目录前缀）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryDto {
    pub id: String,
    #[serde(alias = "owner_id")]
    pub owner_id: String,
    pub name: String,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
    /// 当前用户在该图库的角色（owner/editor/viewer；服务端鉴权细节，客户端不解析用途仅展示）。
    #[serde(default, alias = "my_role")]
    pub my_role: Option<String>,
}

/// 布尔或单值引用双形态（删库/移成员回包的 `deleted/removed` 字段两种权威记载形态：
/// 契约盘点 `{deleted:id}`/`{removed:member}`（值=对象 id）与派工单 `{deleted,…}`/`{removed,…}`
/// （值=布尔）→ untagged 双收，helper 归一两义，禁拍脑袋选边）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum BoolOrId {
    Bool(bool),
    Id(String),
}

/// gallery DELETE 回包（`{deleted,filesDeleted:bool}`，D-VIS-02：默认保留磁盘文件，
/// filesDeleted=true 才物理清理前缀+逐对象；DB 级联硬删两者皆发生）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryDeleteResultDto {
    pub deleted: BoolOrId,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default, alias = "files_deleted")]
    pub files_deleted: bool,
}

impl GalleryDeleteResultDto {
    /// 删除是否成立（Bool 真 / Id 非空两形态均收敛）。
    pub fn deleted_ok(&self) -> bool {
        match &self.deleted {
            BoolOrId::Bool(b) => *b,
            BoolOrId::Id(s) => !s.is_empty(),
        }
    }

    /// 被删图库 id（Id 形态直取；Bool 形态回落顶层 id 字段）。
    pub fn deleted_gallery_id(&self) -> Option<&str> {
        match &self.deleted {
            BoolOrId::Id(s) => Some(s.as_str()),
            BoolOrId::Bool(_) => self.id.as_deref(),
        }
    }
}

/// 图库成员实体（GalleryMember{galleryId,userId,role}；members GET 与 upsert 回包同型）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryMemberDto {
    #[serde(alias = "gallery_id")]
    pub gallery_id: String,
    #[serde(alias = "user_id")]
    pub user_id: String,
    pub role: String,
}

/// gallery member DELETE 回包（`{removed,member...}`；removed 双形态见 `BoolOrId`）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct GalleryMemberRemoveDto {
    pub removed: BoolOrId,
    #[serde(default)]
    pub member: Option<String>,
}

impl GalleryMemberRemoveDto {
    /// 移除是否成立（Bool 真 / Id 非空两形态均收敛）。
    pub fn removed_ok(&self) -> bool {
        match &self.removed {
            BoolOrId::Bool(b) => *b,
            BoolOrId::Id(s) => !s.is_empty(),
        }
    }

    /// 被移成员 userId（Id 形态直取；Bool 形态回落顶层 member 字段）。
    pub fn removed_member(&self) -> Option<&str> {
        match &self.removed {
            BoolOrId::Id(s) => Some(s.as_str()),
            BoolOrId::Bool(_) => self.member.as_deref(),
        }
    }
}

/// albums POST/PUT 请求体（契约 body 口径 `{name}`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlbumNameBody {
    pub name: String,
}

impl AlbumNameBody {
    /// 相册 name 本地先行拦截（盘点 §3 albums POST 行契约口径）：
    /// ① 空/纯空白 → 服务端 400，防呆拦截；
    /// ② >255 字符 → 服务端 422；
    /// ③ 含 csv 分隔符（`;;` 或单竖线）→ 服务端 422。
    /// 同 media CategoryCreateBody::validate 范本口径：只拦必败项，不补服务端未载明的校验。
    pub fn validate(&self) -> Result<(), VisionError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(VisionError::Validation(
                "相册 name 必填（albums POST：空串→400，防呆拦截）".into(),
            ));
        }
        if name.chars().count() > ALBUM_NAME_MAX_LEN {
            return Err(VisionError::Validation(format!(
                "相册 name 超长（≤{ALBUM_NAME_MAX_LEN} 字符，albums POST 契约）"
            )));
        }
        if name.contains(";;") || name.contains('|') {
            return Err(VisionError::Validation(
                "相册 name 禁含 csv 分隔符（;; 或单竖线，albums POST 契约）".into(),
            ));
        }
        Ok(())
    }
}

/// galleries POST/PUT 请求体（契约 body 口径 `{name}`；物理目录语义）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryNameBody {
    pub name: String,
}

impl GalleryNameBody {
    /// 图库 name 本地先行拦截（盘点 §3 galleries POST 行：禁路径分隔符与 `..`）：
    /// name=物理目录名，`..`/斜杠可致路径穿越；空 name 服务端 400。同名 409 属数据态
    /// 冲突不预检（→ VisionError::Conflict 由调用方刷新重试）。
    pub fn validate(&self) -> Result<(), VisionError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(VisionError::Validation(
                "图库 name 必填（galleries POST：空串→400，防呆拦截）".into(),
            ));
        }
        if name.contains("..") {
            return Err(VisionError::Validation(
                "图库 name 禁含 ..（路径穿越风险，galleries POST 契约）".into(),
            ));
        }
        if name.contains('/') || name.contains('\\') {
            return Err(VisionError::Validation(
                "图库 name 禁含路径分隔符（galleries POST 契约：物理目录语义）".into(),
            ));
        }
        Ok(())
    }
}

/// gallery members POST 请求体（契约 body 口径 `{userId,role}`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryMemberBody {
    #[serde(alias = "user_id")]
    pub user_id: String,
    pub role: String,
}

impl GalleryMemberBody {
    /// userId 必填；role ∈ owner/editor/viewer 本地校验（越界服务端 422，省一趟必败往返）。
    pub fn validate(&self) -> Result<(), VisionError> {
        if self.user_id.trim().is_empty() {
            return Err(VisionError::Validation(
                "成员 userId 必填（gallery members POST：空串→400，防呆拦截）".into(),
            ));
        }
        if !matches!(self.role.as_str(), "owner" | "editor" | "viewer") {
            return Err(VisionError::Validation(
                "成员 role 必须 ∈ owner/editor/viewer（越界服务端 422，本地先行拦截）".into(),
            ));
        }
        Ok(())
    }
}

/// albums/{id}/photos POST 请求体（契约 body 口径 `{photoId}`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPhotoAddBody {
    #[serde(alias = "photo_id")]
    pub photo_id: String,
}

/// D-VIS-02 删图库显式确认票据：**构造途径唯一**（`GalleryDeleteAck::new`），
/// UI 必须先向用户二次提示「库内照片/批注/分类/标签/链接/成员将随库全部删除，
/// 无恢复路径」再取票传入 `delete_gallery`。
/// 纪律：确认门只是确认加强，**不替代数据恢复**（D-VIS-02 服务端无恢复路径）；
/// notice_version 与当前文案版本不符的旧票据 `is_current()=false`，delete_gallery 拒绝执行。
#[derive(Debug, Clone, PartialEq)]
pub struct GalleryDeleteAck {
    /// 是否连带物理清理对象存储文件（对应服务端 deleteFiles；false=仅删 DB 行）。
    pub files_deleted: bool,
    /// 取票时确认文案版本（必须等于 `GALLERY_DELETE_NOTICE_VERSION`）。
    pub notice_version: u32,
}

impl GalleryDeleteAck {
    /// 按当前确认文案版本取票（唯一构造途径）。
    pub fn new(files_deleted: bool) -> Self {
        Self {
            files_deleted,
            notice_version: GALLERY_DELETE_NOTICE_VERSION,
        }
    }

    /// 票据是否对应当前确认文案（旧版文案票据显式失效）。
    pub fn is_current(&self) -> bool {
        self.notice_version == GALLERY_DELETE_NOTICE_VERSION
    }
}

/// VIS-23 选择集（本地 UI 多选态）。服务端无批量端点（禁臆造）→ 选择集 + 逐条编排落地。
#[derive(Debug, Clone, PartialEq)]
pub struct PhotoSelection {
    pub photo_ids: Vec<String>,
}

impl PhotoSelection {
    pub fn new(photo_ids: Vec<String>) -> Self {
        Self { photo_ids }
    }

    /// 本地预检 + 归一：空集拒绝；空白 photoId 拒绝；**保序去重**（重复 id 只走一趟）。
    pub fn normalized(&self) -> Result<Vec<String>, VisionError> {
        if self.photo_ids.is_empty() {
            return Err(VisionError::Validation(
                "选择集为空（VIS-23：无服务端批量端点，逐条编排前先行拦截）".into(),
            ));
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<String> = Vec::with_capacity(self.photo_ids.len());
        for id in &self.photo_ids {
            if id.trim().is_empty() {
                return Err(VisionError::Validation(
                    "选择集含空白 photoId（VIS-23 本地预检）".into(),
                ));
            }
            if seen.insert(id.clone()) {
                out.push(id.clone());
            }
        }
        Ok(out)
    }
}

/// 批量单项目结果（失败续跑：错误随行携带不中断，汇总见 `BatchSummary`）。
#[derive(Debug, Clone, PartialEq)]
pub struct BatchOutcome {
    pub photo_id: String,
    /// None=成功；Some=该条失败的错误（透明透传，调用方如实呈现）。
    pub error: Option<VisionError>,
}

impl BatchOutcome {
    pub fn is_ok(&self) -> bool {
        self.error.is_none()
    }
}

/// 批量汇总（串行逐条执行；ok/failed 计数 + 逐项结果，UI 按需展开失败明细）。
#[derive(Debug, Clone, PartialEq)]
pub struct BatchSummary {
    pub ok: usize,
    pub failed: usize,
    pub outcomes: Vec<BatchOutcome>,
}

impl BatchSummary {
    pub fn is_all_ok(&self) -> bool {
        self.failed == 0
    }
}
