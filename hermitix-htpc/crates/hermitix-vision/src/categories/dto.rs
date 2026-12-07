// vision categories DTO (rule-22 split)
#[allow(unused_imports)]
use crate::client::VisionError;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::HashSet;

/// sqlx 错误 → VisionError（DB 层失败归一 Internal，透传原文供排障；同 media library.rs 范本）。
pub fn db_err(e: sqlx::Error) -> VisionError {
    VisionError::Internal(e.to_string())
}

/// categories POST 契约：name ≤255 字符（盘点 §3 categories POST 行）。
pub const CATEGORY_NAME_MAX_LEN: usize = 255;

/// gallery tags POST 契约：name ≤64 字符（盘点 §3 gallery/{id}/tags POST 行）。
pub const TAG_NAME_MAX_LEN: usize = 64;

/// 布尔或单值引用双形态（删标签/删物理分类回包 `{deleted:tagId}`/`{deleted:cid}`=值=对象 id，
/// 派工单 `{deleted,…}`=值=布尔 → untagged 双收，helper 归一，禁拍脑袋选边）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum BoolOrId {
    Bool(bool),
    Id(String),
}

/// 删标签/物理分类回包 `{deleted,cid/id…}`（deleted 双形态见 `BoolOrId`）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedRefDto {
    pub deleted: BoolOrId,
    #[serde(default, alias = "cid")]
    pub id: Option<String>,
}

impl DeletedRefDto {
    /// 删除是否成立（Bool 真 / Id 非空两形态均收敛）。
    pub fn deleted_ok(&self) -> bool {
        match &self.deleted {
            BoolOrId::Bool(b) => *b,
            BoolOrId::Id(s) => !s.is_empty(),
        }
    }

    /// 被删对象 id（Id 形态直取；Bool 形态回落顶层 id/cid 字段）。
    pub fn deleted_id(&self) -> Option<&str> {
        match &self.deleted {
            BoolOrId::Id(s) => Some(s.as_str()),
            BoolOrId::Bool(_) => self.id.as_deref(),
        }
    }
}

/// 分类实体（Category{id,userId,name,color,sort,createdAt,photoCount}，camelCase 平铺）。
/// DTO 双轨：rename_all camelCase + 逐字段 alias 同收 snake_case（盘点列口径）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: String,
    #[serde(default, alias = "user_id")]
    pub user_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub sort: Option<i64>,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
    /// 逻辑 categories GET=链接表子查询计数；物理 gallery/{id}/categories=目录前缀计数
    /// （物理真相口径，两者语义差异见模块 doc；本 DTO 两场景复用）。
    #[serde(default, alias = "photo_count")]
    pub photo_count: Option<i64>,
}

/// categories/{id}/photos POST 回包 `{categoryId,added,alreadyMarked,unknown[]}`
/// （批量幂等标记；未知 photoId 计入 unknown 不中断——客户端如实呈现）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryMarkResultDto {
    #[serde(alias = "category_id")]
    pub category_id: String,
    #[serde(default)]
    pub added: i64,
    #[serde(default, alias = "already_marked")]
    pub already_marked: i64,
    #[serde(default)]
    pub unknown: Vec<String>,
}

/// 标签实体（Tag{id,galleryId,name,createdAt,photoCount}，camelCase 平铺）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagDto {
    pub id: String,
    #[serde(default, alias = "gallery_id")]
    pub gallery_id: Option<String>,
    pub name: String,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
    #[serde(default, alias = "photo_count")]
    pub photo_count: Option<i64>,
}

/// Photo 实体（photo/{photoId}/move 回包：物理+逻辑联动后的全量实体，非 {ok}）。
/// 列集=盘点 §3 photos GET 行（camelCase + snake alias 双收）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDto {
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
    /// 服务端聚合列，禁作过滤键（03 §4.2 实证）。
    #[serde(default, alias = "categories_csv")]
    pub categories_csv: Option<String>,
    #[serde(default, alias = "tags_csv")]
    pub tags_csv: Option<String>,
    #[serde(default, alias = "anno_count")]
    pub anno_count: Option<i64>,
}

/// categories POST 请求体（契约 body 口径 `{name,color?}`；color None 时不出现）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryCreateBody {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl CategoryCreateBody {
    /// name 必填（空/纯空白服务端 400，本地先行拦截防呆）+ ≤255 字符（422）。
    pub fn validate(&self) -> Result<(), VisionError> {
        if self.name.trim().is_empty() {
            return Err(VisionError::Validation(
                "分类 name 必填（categories POST：空串→400，防呆拦截）".into(),
            ));
        }
        if self.name.trim().chars().count() > CATEGORY_NAME_MAX_LEN {
            return Err(VisionError::Validation(format!(
                "分类 name 超长（≤{CATEGORY_NAME_MAX_LEN} 字符，categories POST 契约）"
            )));
        }
        Ok(())
    }
}

/// categories PUT 请求体（契约 body 口径 `{name?,color?}` 部分更新；None 字段不出现在 body）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryUpdateBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl CategoryUpdateBody {
    /// 部分更新本地预检：① name Some 则必填非空 ≤255（空串服务端 400）；
    /// ② 全 None=空更新先行拦截（服务端无字段可改，语义上必败）。
    pub fn validate(&self) -> Result<(), VisionError> {
        if let Some(name) = self.name.as_deref() {
            if name.trim().is_empty() {
                return Err(VisionError::Validation(
                    "分类 name 传了就不能为空串（categories PUT：空串→400）".into(),
                ));
            }
            if name.trim().chars().count() > CATEGORY_NAME_MAX_LEN {
                return Err(VisionError::Validation(format!(
                    "分类 name 超长（≤{CATEGORY_NAME_MAX_LEN} 字符，categories PUT 契约）"
                )));
            }
        }
        if self.name.is_none() && self.color.is_none() {
            return Err(VisionError::Validation(
                "分类更新体全空（categories PUT 部分更新：name/color 至少传一项）".into(),
            ));
        }
        Ok(())
    }
}

/// gallery/{id}/categories POST 请求体（契约 body 口径 `{name}`；物理目录语义）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GalleryCategoryNameBody {
    pub name: String,
}

impl GalleryCategoryNameBody {
    /// 物理分类 name 本地预检（盘点 §3 gallery/{id}/categories POST 行：禁路径分隔符）：
    /// name=物理子目录名，`..`/斜杠可致路径穿越；空 name→400。同名 409 属数据态冲突不预检。
    pub fn validate(&self) -> Result<(), VisionError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(VisionError::Validation(
                "物理分类 name 必填（gallery categories POST：空串→400，防呆拦截）".into(),
            ));
        }
        if name.contains("..") {
            return Err(VisionError::Validation(
                "物理分类 name 禁含 ..（路径穿越风险，gallery categories POST 契约）".into(),
            ));
        }
        if name.contains('/') || name.contains('\\') {
            return Err(VisionError::Validation(
                "物理分类 name 禁含路径分隔符（gallery categories POST 契约：物理目录语义）".into(),
            ));
        }
        Ok(())
    }
}

/// category/{id} 物理 PUT 请求体（契约 body 口径 `{name}`；改名=服务端目录迁移）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryRenameBody {
    pub name: String,
}

impl CategoryRenameBody {
    /// 同 `GalleryCategoryNameBody::validate` 口径：非空 + 禁路径分隔符/`..`
    /// （name=物理目录名）。**client 只发请求，禁本地推演目录迁移结果**（模块 doc）。
    pub fn validate(&self) -> Result<(), VisionError> {
        GalleryCategoryNameBody {
            name: self.name.clone(),
        }
        .validate()
    }
}

/// gallery/{id}/tags POST 请求体（契约 body 口径 `{name}`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagCreateBody {
    pub name: String,
}

impl TagCreateBody {
    /// name 本地先行拦截（盘点 §3 gallery/{id}/tags POST 行契约口径）：
    /// ① 空/纯空白 → 400 防呆；② >64 字符 → 422；③ 含 csv 分隔符（;; 或单竖线）→ 422。
    /// 同名幂等（findByName 命中即回既有）属服务端口径，不预检。
    pub fn validate(&self) -> Result<(), VisionError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(VisionError::Validation(
                "标签 name 必填（gallery tags POST：空串→400，防呆拦截）".into(),
            ));
        }
        if name.chars().count() > TAG_NAME_MAX_LEN {
            return Err(VisionError::Validation(format!(
                "标签 name 超长（≤{TAG_NAME_MAX_LEN} 字符，gallery tags POST 契约）"
            )));
        }
        if name.contains(";;") || name.contains('|') {
            return Err(VisionError::Validation(
                "标签 name 禁含 csv 分隔符（;; 或单竖线，gallery tags POST 契约）".into(),
            ));
        }
        Ok(())
    }
}

/// photo/{photoId}/tags POST 请求体（契约 body 口径 `{names:[...]}` 按名 upsert+link）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhotoTagNamesBody {
    pub names: Vec<String>,
}

impl PhotoTagNamesBody {
    /// 空 names 服务端 400——本地先行拦截防呆；空白条目同拦（逐个 name 均走 TagCreateBody 口径）。
    pub fn validate(&self) -> Result<(), VisionError> {
        if self.names.is_empty() {
            return Err(VisionError::Validation(
                "标签 names 不能为空数组（photo tags POST：空 names→400，防呆拦截）".into(),
            ));
        }
        for name in &self.names {
            TagCreateBody { name: name.clone() }.validate()?;
        }
        Ok(())
    }
}

/// photo/{photoId}/move 请求体（契约 body 口径 `{categoryId?,categoryName?}`；
/// 两者皆空=移回图库根（合法语义，不拦）；None 字段不出现在 body）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_name: Option<String>,
}

impl MoveBody {
    /// Some 但空白的目标先行拦截（categoryId 空串/categoryName 空白服务端 400/422）；
    /// 两者皆 None=移回图库根=合法，放行。
    pub fn validate(&self) -> Result<(), VisionError> {
        if let Some(id) = self.category_id.as_deref() {
            if id.trim().is_empty() {
                return Err(VisionError::Validation(
                    "move categoryId 传了就不能为空白（photo move POST：空串→400）".into(),
                ));
            }
        }
        if let Some(name) = self.category_name.as_deref() {
            if name.trim().is_empty() {
                return Err(VisionError::Validation(
                    "move categoryName 传了就不能为空白（photo move POST：空白→422）".into(),
                ));
            }
        }
        Ok(())
    }
}
