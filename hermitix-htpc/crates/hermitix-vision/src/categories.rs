//! categories（M4-c，vision-albums-worker 施工）：分类管理=分类树增删改+打标+标签体系。
//! 页面 vision.categories｜功能点 VIS-21/32｜契约锚点 categories 端点组+gallery/{id}/categories
//! 物理组+category/{id} 物理 PUT/DELETE+photo/{photoId}/move+tags 六端点。
//! 物理 category 改名=服务端目录迁移+object_key/thumb_key 回写（client 只发请求，禁本地推演结果）；
//! categories_csv/tags_csv 为服务端聚合列禁作过滤键（03 §4.2 实证，真过滤走 photo_categories/photo_tags）。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/图片领域/契约盘点.md §3 十二列盘点表）：
//! - categories 族（逻辑分类）：
//!   `GET /api/vision/categories` List<Category{id,userId,name,color,sort,createdAt,photoCount}>
//!   全量（listByUser 按 user_id，photo_count=链接表子查询）；
//!   `POST /api/vision/categories` body `{name,color?}` 回 200 Category 实体（name 必填 ≤255，
//!   本地先行拦截防呆）；
//!   `PUT /api/vision/categories/{id}` body `{name?,color?}` 部分更新（回 Category 实体；
//!   创建者所有权 403→VisionError::Forbidden，客户端不本地判属主）；
//!   `DELETE /api/vision/categories/{id}` **204 无体**（逻辑删：解绑 photo_links+删行，不动物体）；
//!   `POST /api/vision/categories/{id}/photos` body `{photoIds:[...]}` 回
//!   `{categoryId,added,alreadyMarked,unknown[]}`（批量幂等标记；未知 photoId 计入 unknown
//!   不中断——客户端如实呈现 unknown 列表，本地投影照抄「unknown 不 link」收敛）；
//!   `DELETE /api/vision/categories/{id}/photos/{photoId}` **204 无体**。
//! - 分类物理联动族（V2.1，物理目录语义）：
//!   `GET /api/vision/gallery/{id}/categories` List<Category>；**photo_count=物理目录前缀计数=
//!   物理真相口径**（doc 注明与逻辑 categories GET 的 photoCount（链接表子查询）语义差异）；
//!   `POST /api/vision/gallery/{id}/categories` body `{name}` 回 200 Category 实体（物理建子目录
//!   +.keep 哨兵；同名 409；禁路径分隔符本地预检）；
//!   `PUT /api/vision/category/{id}` body `{name}`：改名=服务端目录迁移+object_key/thumb_key
//!   回写+旧哨兵清理（`VisionSyncService.moveCategoryPhotos`）——**client 只发请求，禁本地推演
//!   迁移结果**（本地仅按回包 Category 实体投影缓存）；存储降级 502→VisionError::External；
//!   `DELETE /api/vision/category/{id}` 回 `{deleted:cid}`（物理删：目录非空 remaining>0
//!   服务端 422 拒绝→如实呈现，**禁客户端预清空**）；
//!   `POST /api/vision/photo/{photoId}/move` body `{categoryId?,categoryName?}` 回 **Photo 实体**
//!   （04 §4.2「{ok}」记载作废）；物理+逻辑联动对象/缩略图迁移+分类链接替换；
//!   categoryId/categoryName 皆空=移回图库根。
//! - 标签六端点：
//!   `GET /api/vision/gallery/{id}/tags` List<Tag{id,galleryId,name,createdAt,photoCount}>；
//!   `POST /api/vision/gallery/{id}/tags` body `{name}` 回 Tag 实体 200（同名幂等返回既有
//!   findByName 命中即回；name ≤64、禁 csv 分隔符本地预检）；
//!   `DELETE /api/vision/tag/{tagId}` 回 `{deleted:tagId}`（级联解绑 photo_tag）；
//!   `GET /api/vision/photo/{photoId}/tags` List<Tag>（viewer+）；
//!   `POST /api/vision/photo/{photoId}/tags` body `{names:[...]}` 回 **List<Tag>**（按名 upsert
//!   +link，返回该照片全部标签；空 names 服务端 400——本地先行拦截）；
//!   `DELETE /api/vision/photo/{photoId}/tag/{tagId}` 回 **List<Tag>**（解绑后剩余标签，**非 204**）。
//! - 铁律：categories_csv/tags_csv 是服务端聚合列**禁作过滤键**（真过滤走 db photo_categories/
//!   photo_tags 本地投影）；本地缓存经 db categories/tags 仓储投影。

use std::collections::HashSet;

use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{VisionClient, VisionError};
use crate::db;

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

/// categories GET：全量分类清单（服务端 user_id 过滤，客户端不二次过滤）。
pub async fn fetch_categories(client: &VisionClient) -> Result<Vec<CategoryDto>, VisionError> {
    client
        .get("/api/vision/categories", Queue::Interactive)
        .await
}

/// categories POST：新建分类（Category 实体回 200；name 必填本地拦截，color 可省）。
/// 本地同调用 upsert 回包实体（不回滚语义）。
pub async fn create_category(
    client: &VisionClient,
    pool: &SqlitePool,
    name: &str,
    color: Option<&str>,
) -> Result<CategoryDto, VisionError> {
    let body = CategoryCreateBody {
        name: name.to_string(),
        color: color.map(str::to_string),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .post_json("/api/vision/categories", &body, Queue::Interactive)
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// categories PUT：部分更新 name/color（回 Category 实体；创建者所有权 403→Forbidden）。
pub async fn update_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
    name: Option<&str>,
    color: Option<&str>,
) -> Result<CategoryDto, VisionError> {
    let body = CategoryUpdateBody {
        name: name.map(str::to_string),
        color: color.map(str::to_string),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .put_json(
            &format!("/api/vision/categories/{id}"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// categories DELETE：**204 无体**（逻辑删：解绑 photo_links+删行，不动物体）。
/// `delete_req::<Value> -> Ok(None)`=204 契约内正常成功态（Some 非空体同样收敛为成功）。
/// 本地同调用收敛：同一事务内先 unlink_all_by_category（解绑联结）后 delete_category
/// （幂等硬删，0 行=本地已不存在不报错）——镜像服务端收敛顺序（db-02 §3.3）。
pub async fn delete_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(&format!("/api/vision/categories/{id}"), Queue::Interactive)
        .await?;
    delete_category_local(pool, id).await
}

/// 分类删侧本地收敛（幂等：先清联结再删行，同事务保原子；0 行不报错）。
async fn delete_category_local(pool: &SqlitePool, id: &str) -> Result<(), VisionError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    db::categories::unlink_all_by_category(&mut *tx, id)
        .await
        .map_err(db_err)?;
    db::categories::delete_category(&mut *tx, id)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// categories/{id}/photos POST：批量幂等打标（回 `{categoryId,added,alreadyMarked,unknown[]}`；
/// 未知 photoId 计入 unknown 不中断——客户端如实呈现）。
/// 本地同调用投影：**照抄服务端口径**——unknown 集合内的 id 不 link（服务端未标记，
/// 本地镜像不超前），其余 id 走 link_category（INSERT OR IGNORE 幂等，无 FK 约束）。
pub async fn mark_category_photos(
    client: &VisionClient,
    pool: &SqlitePool,
    category_id: &str,
    photo_ids: &[String],
) -> Result<CategoryMarkResultDto, VisionError> {
    let body = PhotoIdsBody {
        photo_ids: photo_ids.to_vec(),
    };
    let dto: CategoryMarkResultDto = client
        .post_json(
            &format!("/api/vision/categories/{category_id}/photos"),
            &body,
            Queue::Interactive,
        )
        .await?;
    project_category_marks(pool, category_id, photo_ids, &dto.unknown).await?;
    Ok(dto)
}

/// categories/{id}/photos POST 请求体（契约 body 口径 `{photoIds:[...]}`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoIdsBody {
    #[serde(alias = "photo_ids")]
    pub photo_ids: Vec<String>,
}

/// 批量打标本地投影：unknown 跳过、其余幂等 link（返回本地新联结行数）。
async fn project_category_marks(
    pool: &SqlitePool,
    category_id: &str,
    photo_ids: &[String],
    unknown: &[String],
) -> Result<u64, VisionError> {
    let skip: HashSet<&str> = unknown.iter().map(String::as_str).collect();
    let mut linked = 0u64;
    for id in photo_ids {
        if skip.contains(id.as_str()) {
            continue; // 服务端未标记（unknown），本地镜像不超前
        }
        linked += db::categories::link_category(pool, id, category_id)
            .await
            .map_err(db_err)?;
    }
    Ok(linked)
}

/// categories/{id}/photos/{photoId} DELETE：**204 无体**（解单条分类链接）。
/// 本地同调用收敛：unlink_category（幂等，0 行=本地已无联结不报错）。
pub async fn unmark_category_photo(
    client: &VisionClient,
    pool: &SqlitePool,
    category_id: &str,
    photo_id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(
            &format!("/api/vision/categories/{category_id}/photos/{photo_id}"),
            Queue::Interactive,
        )
        .await?;
    db::categories::unlink_category(pool, photo_id, category_id)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// gallery/{id}/categories GET：图库物理分类清单。
/// 注意 photo_count 语义差异：本清单 photo_count=**物理目录前缀计数（物理真相口径）**，
/// 与逻辑 `GET /api/vision/categories` 的 photoCount（链接表子查询）不同源——UI 同屏
/// 展示两族时须分区标注，禁混同为同一数字。
pub async fn fetch_gallery_categories(
    client: &VisionClient,
    gallery_id: &str,
) -> Result<Vec<CategoryDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/gallery/{gallery_id}/categories"),
            Queue::Interactive,
        )
        .await
}

/// gallery/{id}/categories POST：物理建分类（Category 实体回 200；物理建子目录+.keep 哨兵；
/// name 本地预检（非空+禁路径分隔符/..）；同名 409→VisionError::Conflict 刷新重试）。
/// 本地同调用 upsert 回包实体（不回滚语义）。
pub async fn create_gallery_category(
    client: &VisionClient,
    pool: &SqlitePool,
    gallery_id: &str,
    name: &str,
) -> Result<CategoryDto, VisionError> {
    let body = GalleryCategoryNameBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .post_json(
            &format!("/api/vision/gallery/{gallery_id}/categories"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// category/{id} 物理 PUT：改名（回 Category 实体）。
/// 改名=服务端物理目录迁移+object_key/thumb_key 回写+旧哨兵清理——**client 只发请求，
/// 禁本地推演迁移结果**（本地仅按回包实体投影缓存）；存储降级 502→VisionError::External。
pub async fn rename_physical_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
    name: &str,
) -> Result<CategoryDto, VisionError> {
    let body = CategoryRenameBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: CategoryDto = client
        .put_json(
            &format!("/api/vision/category/{id}"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_category(pool, &dto).await?;
    Ok(dto)
}

/// category/{id} 物理 DELETE：回 `{deleted:cid}`（物理删：目录非空 remaining>0 服务端
/// 422 拒绝→如实呈现，**禁客户端预清空**）。
/// 本地同调用收敛：同事务先 unlink_all_by_category 后 delete_category（幂等，0 行不报错）。
pub async fn delete_physical_category(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<DeletedRefDto, VisionError> {
    let dto: DeletedRefDto = client
        .delete_req(&format!("/api/vision/category/{id}"), Queue::Interactive)
        .await?
        .expect("物理 category DELETE 有体回包（Ok(None)=契约漂移，按 unwrap 兜底）");
    delete_category_local(pool, id).await?;
    Ok(dto)
}

/// photo/{photoId}/move POST：照片移类（回 **Photo 实体**非 {ok}）。
/// categoryId/categoryName 皆空=移回图库根（合法语义）；两者互斥目标由服务端裁决
/// （同时传时服务端口径优先，客户端不猜）。
/// 本地同调用投影：按回包实体整行收敛 object_key/thumb_key/categories_csv 三列
/// （不回滚语义：本地无该照片行时跳过）——**photo_categories 联结表层不在本函数内改**：
/// 本地无 unlink_all_by_photo 原语（db 冻结构），链接替换由下次服务端整批投影收敛。
pub async fn move_photo(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    category_id: Option<&str>,
    category_name: Option<&str>,
) -> Result<PhotoDto, VisionError> {
    let body = MoveBody {
        category_id: category_id.map(str::to_string),
        category_name: category_name.map(str::to_string),
    };
    body.validate()?;
    let dto: PhotoDto = client
        .post_json(
            &format!("/api/vision/photo/{photo_id}/move"),
            &body,
            Queue::Interactive,
        )
        .await?;
    project_moved_photo(pool, &dto).await?;
    Ok(dto)
}

/// move 回包 Photo 实体 → 本地行收敛（object_key/thumb_key/categories_csv 按回包直写；
/// 本地无行跳过；其余列不动=不回滚语义）。
async fn project_moved_photo(pool: &SqlitePool, dto: &PhotoDto) -> Result<(), VisionError> {
    if let Some(mut row) = db::photos::get_photo(pool, &dto.id).await.map_err(db_err)? {
        row.object_key = dto.object_key.clone();
        row.thumb_key = dto.thumb_key.clone();
        row.categories_csv = dto.categories_csv.clone();
        db::photos::upsert_photos(pool, std::slice::from_ref(&row))
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// gallery/{id}/tags GET：图库标签清单（List<Tag> 全量，viewer+）。
pub async fn fetch_gallery_tags(
    client: &VisionClient,
    gallery_id: &str,
) -> Result<Vec<TagDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/gallery/{gallery_id}/tags"),
            Queue::Interactive,
        )
        .await
}

/// gallery/{id}/tags POST：建标签（Tag 实体回 200；同名幂等返回既有 findByName 命中即回；
/// name ≤64、禁 csv 分隔符本地预检；空名/超长/分隔符服务端 400/422）。
/// 本地同调用 upsert 回包实体（不回滚语义）。
pub async fn create_gallery_tag(
    client: &VisionClient,
    pool: &SqlitePool,
    gallery_id: &str,
    name: &str,
) -> Result<TagDto, VisionError> {
    let body = TagCreateBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: TagDto = client
        .post_json(
            &format!("/api/vision/gallery/{gallery_id}/tags"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_tag(pool, &dto).await?;
    Ok(dto)
}

/// tag/{tagId} DELETE：删标签（回 `{deleted:tagId}`；级联解绑 photo_tag）。
/// 本地同调用收敛：同事务先 unlink_all_by_tag 后 delete_tag（幂等，0 行不报错）。
pub async fn delete_tag(
    client: &VisionClient,
    pool: &SqlitePool,
    tag_id: &str,
) -> Result<DeletedRefDto, VisionError> {
    let dto: DeletedRefDto = client
        .delete_req(&format!("/api/vision/tag/{tag_id}"), Queue::Interactive)
        .await?
        .expect("tag DELETE 有体回包（Ok(None)=契约漂移，按 unwrap 兜底）");
    delete_tag_local(pool, tag_id).await?;
    Ok(dto)
}

/// 标签删侧本地收敛（幂等：先清联结再删行，同事务保原子；0 行不报错）。
async fn delete_tag_local(pool: &SqlitePool, tag_id: &str) -> Result<(), VisionError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    db::tags::unlink_all_by_tag(&mut *tx, tag_id)
        .await
        .map_err(db_err)?;
    db::tags::delete_tag(&mut *tx, tag_id)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// photo/{photoId}/tags GET：照片维度标签清单（List<Tag>，viewer+）。
pub async fn fetch_photo_tags(
    client: &VisionClient,
    photo_id: &str,
) -> Result<Vec<TagDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/photo/{photo_id}/tags"),
            Queue::Interactive,
        )
        .await
}

/// photo/{photoId}/tags POST：按名 upsert+link（回 **List<Tag>**=该照片全部标签；
/// 空 names 服务端 400——本地先行拦截）。
/// 本地同调用收敛：回包全量 tags upsert 落缓存 + 逐条 link（幂等）——本地投影与服务端
/// 回包收敛到同一全集（不猜增量）。
pub async fn add_photo_tags(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    names: &[String],
) -> Result<Vec<TagDto>, VisionError> {
    let body = PhotoTagNamesBody {
        names: names.to_vec(),
    };
    body.validate()?;
    let dtos: Vec<TagDto> = client
        .post_json(
            &format!("/api/vision/photo/{photo_id}/tags"),
            &body,
            Queue::Interactive,
        )
        .await?;
    project_photo_tags(pool, photo_id, &dtos).await?;
    Ok(dtos)
}

/// photo/{photoId}/tag/{tagId} DELETE：解绑（回 **List<Tag>**=解绑后剩余标签，**非 204**）。
/// 本地同调用收敛：unlink_tag（幂等）+ 回包剩余 tags upsert 落缓存（不猜存量）。
pub async fn remove_photo_tag(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    tag_id: &str,
) -> Result<Vec<TagDto>, VisionError> {
    let dtos: Vec<TagDto> = client
        .delete_req(
            &format!("/api/vision/photo/{photo_id}/tag/{tag_id}"),
            Queue::Interactive,
        )
        .await?
        .expect("photo/tag 解绑回 List<Tag> 有体（Ok(None)=契约漂移，按 unwrap 兜底）");
    db::tags::unlink_tag(pool, photo_id, tag_id)
        .await
        .map_err(db_err)?;
    project_photo_tags(pool, photo_id, &dtos).await?;
    Ok(dtos)
}

/// 照片标签本地投影：tags upsert 落缓存 + 逐条 link photo（幂等 INSERT OR IGNORE）。
async fn project_photo_tags(
    pool: &SqlitePool,
    photo_id: &str,
    tags: &[TagDto],
) -> Result<(), VisionError> {
    let rows: Vec<db::tags::TagRow> = tags.iter().map(tag_to_row).collect();
    db::tags::upsert_tags(pool, &rows).await.map_err(db_err)?;
    for tag in tags {
        db::tags::link_tag(pool, photo_id, &tag.id)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// CategoryDto → 缓存行（db categories 仓储四列）。
pub fn category_to_row(dto: &CategoryDto) -> db::categories::CategoryRow {
    db::categories::CategoryRow {
        id: dto.id.clone(),
        name: dto.name.clone(),
        color: dto.color.clone(),
        sort: dto.sort.unwrap_or(0),
    }
}

/// 单分类投影落缓存（create/update/rename 回包同调用 upsert；幂等）。
pub async fn cache_category(pool: &SqlitePool, dto: &CategoryDto) -> Result<(), VisionError> {
    db::categories::upsert_categories(pool, &[category_to_row(dto)])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 分类整批投影（幂等 upsert；返回缓存行数）。
pub async fn cache_categories(
    pool: &SqlitePool,
    dtos: &[CategoryDto],
) -> Result<usize, VisionError> {
    let rows: Vec<db::categories::CategoryRow> = dtos.iter().map(category_to_row).collect();
    let n = db::categories::upsert_categories(pool, &rows)
        .await
        .map_err(db_err)?;
    Ok(n as usize)
}

/// 分类读侧同步：服务端拉全量 → 落缓存镜像（返回缓存行数）。
pub async fn sync_categories(
    client: &VisionClient,
    pool: &SqlitePool,
) -> Result<usize, VisionError> {
    let dtos = fetch_categories(client).await?;
    cache_categories(pool, &dtos).await
}

/// 本地分类清单（首帧快照读；缓存投影，服务端为真相）。
pub async fn local_categories(
    pool: &SqlitePool,
) -> Result<Vec<db::categories::CategoryRow>, VisionError> {
    db::categories::list_categories(pool).await.map_err(db_err)
}

/// 本地照片分类（photo_categories 联结表真过滤；categories_csv 禁作过滤键，03 §4.2 实证）。
pub async fn local_categories_by_photo(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Vec<db::categories::CategoryRow>, VisionError> {
    db::categories::list_categories_by_photo(pool, photo_id)
        .await
        .map_err(db_err)
}

/// TagDto → 缓存行（db tags 仓储两列）。
pub fn tag_to_row(dto: &TagDto) -> db::tags::TagRow {
    db::tags::TagRow {
        id: dto.id.clone(),
        name: dto.name.clone(),
    }
}

/// 标签整批投影（幂等 upsert；返回缓存行数）。
pub async fn cache_tags(pool: &SqlitePool, dtos: &[TagDto]) -> Result<usize, VisionError> {
    let rows: Vec<db::tags::TagRow> = dtos.iter().map(tag_to_row).collect();
    let n = db::tags::upsert_tags(pool, &rows).await.map_err(db_err)?;
    Ok(n as usize)
}

/// 单标签投影落缓存（create_gallery_tag 回包同调用 upsert；幂等）。
pub async fn cache_tag(pool: &SqlitePool, dto: &TagDto) -> Result<(), VisionError> {
    db::tags::upsert_tags(pool, &[tag_to_row(dto)])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 本地标签清单（缓存投影读）。
pub async fn local_tags(pool: &SqlitePool) -> Result<Vec<db::tags::TagRow>, VisionError> {
    db::tags::list_tags(pool).await.map_err(db_err)
}

/// 本地照片标签（photo_tags 联结表真过滤；tags_csv 禁作过滤键，03 §4.2 实证）。
pub async fn local_tags_by_photo(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Vec<db::tags::TagRow>, VisionError> {
    db::tags::list_tags_by_photo(pool, photo_id)
        .await
        .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn cat_dto(
        id: &str,
        name: &str,
        color: Option<&str>,
        sort: i64,
        count: Option<i64>,
    ) -> CategoryDto {
        CategoryDto {
            id: id.to_string(),
            user_id: Some("u-1".to_string()),
            name: name.to_string(),
            color: color.map(Into::into),
            sort: Some(sort),
            created_at: Some("2026-11-01T10:00:00.000Z".to_string()),
            photo_count: count,
        }
    }

    fn tag_dto(id: &str, name: &str, count: Option<i64>) -> TagDto {
        TagDto {
            id: id.to_string(),
            gallery_id: Some("g-1".to_string()),
            name: name.to_string(),
            created_at: Some("2026-11-01T10:00:00.000Z".to_string()),
            photo_count: count,
        }
    }

    fn photo_row(id: &str, object_key: &str) -> db::photos::PhotoRow {
        db::photos::PhotoRow {
            id: id.to_string(),
            object_key: Some(object_key.to_string()),
            file_size: Some(2048),
            width: Some(1920),
            height: Some(1080),
            format: Some("jpg".into()),
            taken_at: Some("2026-11-01T10:00:00.000Z".into()),
            thumb_key: Some(format!("thumb-{id}")),
            categories_csv: Some("风景".into()),
            anno_count: 0,
            tags_csv: None,
            camera: None,
            lens: None,
            iso: None,
            aperture: None,
            shutter: None,
            gps: None,
            favorite: false,
            album_id: None,
            description: None,
            deleted: false,
            deleted_at: None,
            purge_after: None,
        }
    }

    /// CategoryDto 双形态解析（逻辑/物理两族清单复用；photo_count 可空）。
    #[tokio::test]
    async fn category_dto_parses_both_cases() {
        let camel: CategoryDto = serde_json::from_str(
            r##"{"id":"c1","userId":"u1","name":"风景","color":"#3b82f6","sort":10,
             "createdAt":"2026-11-01T10:00:00.000Z","photoCount":7}"##,
        )
        .unwrap();
        assert_eq!(camel.color.as_deref(), Some("#3b82f6"));
        assert_eq!(camel.sort, Some(10));
        assert_eq!(camel.photo_count, Some(7));
        let snake: CategoryDto = serde_json::from_str(
            r#"{"id":"c2","user_id":"u1","name":"旅行","color":null,"sort":null,
             "created_at":null,"photo_count":null}"#,
        )
        .unwrap();
        assert_eq!(snake.color, None);
        assert_eq!(snake.photo_count, None, "photo_count 可空");
    }

    /// 批量打标回包：unknown 计入不中断（客户端如实呈现）+ 计数双轨迹。
    #[test]
    fn category_mark_result_dto_parses_unknown_not_interrupt() {
        let dto: CategoryMarkResultDto = serde_json::from_str(
            r#"{"categoryId":"c1","added":2,"alreadyMarked":1,"unknown":["pX","pY"]}"#,
        )
        .unwrap();
        assert_eq!(dto.category_id, "c1");
        assert_eq!((dto.added, dto.already_marked), (2, 1));
        assert_eq!(dto.unknown, vec!["pX".to_string(), "pY".to_string()]);
        let snake: CategoryMarkResultDto =
            serde_json::from_str(r#"{"category_id":"c1","added":0,"already_marked":3}"#).unwrap();
        assert_eq!(snake.already_marked, 3);
        assert!(snake.unknown.is_empty(), "unknown 缺失按空数组");
    }

    /// 删回包双形态（`{deleted:cid}` 与 `{deleted:bool,id}`）+ 空 id 收敛为未成立。
    #[test]
    fn deleted_ref_dto_parses_both_cases() {
        let id_form: DeletedRefDto = serde_json::from_str(r#"{"deleted":"c9"}"#).unwrap();
        assert!(id_form.deleted_ok());
        assert_eq!(id_form.deleted_id(), Some("c9"));
        let bool_form: DeletedRefDto =
            serde_json::from_str(r#"{"deleted":true,"id":"t9"}"#).unwrap();
        assert!(bool_form.deleted_ok());
        assert_eq!(bool_form.deleted_id(), Some("t9"));
        let empty: DeletedRefDto = serde_json::from_str(r#"{"deleted":""}"#).unwrap();
        assert!(!empty.deleted_ok(), "空 id 不当成功");
    }

    /// 分类写体 serde 两形态 + 本地预检（create 空名/超长；update 全 None=空更新）。
    #[test]
    fn category_write_bodies_serde_and_validation() {
        // create：color None 不出现 body；有则 camelCase。
        assert_eq!(
            serde_json::to_value(CategoryCreateBody {
                name: "风景".into(),
                color: None
            })
            .unwrap(),
            serde_json::json!({"name": "风景"})
        );
        assert_eq!(
            serde_json::to_value(CategoryCreateBody {
                name: "风景".into(),
                color: Some("#f00".into())
            })
            .unwrap(),
            serde_json::json!({"name": "风景", "color": "#f00"})
        );
        // update：部分更新 None 跳过；全 None=空 body（validate 拦下）。
        assert_eq!(
            serde_json::to_value(CategoryUpdateBody {
                name: Some("旅行".into()),
                color: None
            })
            .unwrap(),
            serde_json::json!({"name": "旅行"})
        );
        assert_eq!(
            serde_json::to_value(CategoryUpdateBody {
                name: None,
                color: Some("#0f0".into())
            })
            .unwrap(),
            serde_json::json!({"color": "#0f0"})
        );
        assert_eq!(
            serde_json::to_value(CategoryUpdateBody::default()).unwrap(),
            serde_json::json!({})
        );
        // 预检：create 空/超长拦；update 空 name 拦、全 None 拦、单 color 放行。
        assert!(matches!(
            CategoryCreateBody {
                name: "  ".into(),
                color: None
            }
            .validate(),
            Err(VisionError::Validation(_))
        ));
        assert!(matches!(
            CategoryCreateBody {
                name: "x".repeat(256),
                color: None
            }
            .validate(),
            Err(VisionError::Validation(_))
        ));
        assert!(CategoryCreateBody {
            name: "风景".into(),
            color: None
        }
        .validate()
        .is_ok());
        assert!(matches!(
            CategoryUpdateBody {
                name: Some(String::new()),
                color: None
            }
            .validate(),
            Err(VisionError::Validation(_))
        ));
        assert!(
            matches!(
                CategoryUpdateBody::default().validate(),
                Err(VisionError::Validation(_))
            ),
            "全 None=空更新先行拦截"
        );
        assert!(CategoryUpdateBody {
            name: None,
            color: Some("#0f0".into())
        }
        .validate()
        .is_ok());
        // 反序列化 roundtrip：字段名 name/color 与服务端契约 body 一致。
        let back: CategoryUpdateBody =
            serde_json::from_str(r##"{"name":"旅行","color":"#f00"}"##).unwrap();
        assert_eq!(back.name.as_deref(), Some("旅行"));
    }

    /// 物理分类/图库名本地预检：空、路径分隔符（/ 与 \）、.. 三条（物理目录语义）。
    #[test]
    fn gallery_category_and_rename_bodies_validation() {
        let ok = |name: &str| GalleryCategoryNameBody { name: name.into() }.validate();
        assert!(matches!(ok(""), Err(VisionError::Validation(_))));
        assert!(matches!(ok("a/b"), Err(VisionError::Validation(_))));
        assert!(matches!(ok("..\\x"), Err(VisionError::Validation(_))));
        assert!(ok("2026-旅行").is_ok());
        // 物理 rename 复用同口径（client 只发请求，禁本地推演迁移结果）。
        assert!(CategoryRenameBody {
            name: "a..b".into()
        }
        .validate()
        .is_err());
        assert!(CategoryRenameBody {
            name: "2026-旅行".into()
        }
        .validate()
        .is_ok());
        assert_eq!(
            serde_json::to_value(CategoryRenameBody { name: "n".into() }).unwrap(),
            serde_json::json!({"name": "n"})
        );
    }

    /// 标签名本地预检：空、>64、csv 分隔符（;; 与单竖线）三条。
    #[test]
    fn tag_create_body_validation() {
        let ok = |name: &str| TagCreateBody { name: name.into() }.validate();
        assert!(matches!(ok(""), Err(VisionError::Validation(_))));
        assert!(matches!(
            ok(&"x".repeat(65)),
            Err(VisionError::Validation(_))
        ));
        assert!(ok(&"x".repeat(64)).is_ok(), "64 字符边界放行");
        assert!(matches!(ok("a;;b"), Err(VisionError::Validation(_))));
        assert!(matches!(ok("a|b"), Err(VisionError::Validation(_))));
        assert!(ok("海边").is_ok());
        assert_eq!(
            serde_json::to_value(TagCreateBody {
                name: "海边".into()
            })
            .unwrap(),
            serde_json::json!({"name": "海边"})
        );
    }

    /// photo tags 写体：空 names/空白条目本地拦截（服务端 400）；序列化 camelCase。
    #[test]
    fn photo_tag_names_body_rejects_empty_and_blank() {
        assert!(
            matches!(
                PhotoTagNamesBody { names: vec![] }.validate(),
                Err(VisionError::Validation(_))
            ),
            "空 names 先行拦截"
        );
        assert!(
            matches!(
                PhotoTagNamesBody {
                    names: vec!["海边".into(), "  ".into()]
                }
                .validate(),
                Err(VisionError::Validation(_))
            ),
            "空白条目逐个拦"
        );
        assert!(PhotoTagNamesBody {
            names: vec!["海边".into(), "家庭".into()]
        }
        .validate()
        .is_ok());
        assert_eq!(
            serde_json::to_value(PhotoTagNamesBody {
                names: vec!["海边".into()]
            })
            .unwrap(),
            serde_json::json!({"names": ["海边"]})
        );
        // move 体：None 字段 skip；空 id/空白 name 拦；皆 None=移回根放行。
        assert_eq!(
            serde_json::to_value(MoveBody::default()).unwrap(),
            serde_json::json!({}),
            "皆空 body=移回图库根"
        );
        assert_eq!(
            serde_json::to_value(MoveBody {
                category_id: Some("c1".into()),
                category_name: None
            })
            .unwrap(),
            serde_json::json!({"categoryId": "c1"})
        );
        assert!(MoveBody {
            category_id: Some(String::new()),
            category_name: None
        }
        .validate()
        .is_err());
        assert!(MoveBody {
            category_id: None,
            category_name: Some("  ".into())
        }
        .validate()
        .is_err());
        assert!(MoveBody::default().validate().is_ok());
    }

    /// move 回包 Photo 实体解析（非 {ok}；04 §4.2 记载作废）+ 本地投影收敛。
    #[tokio::test]
    async fn move_body_serde_and_photo_dto_roundtrip() {
        let dto: PhotoDto = serde_json::from_str(
            r#"{"id":"p1","userId":"u1","objectKey":"g1/2026/p1.jpg","fileSize":2048,
             "width":1920,"height":1080,"format":"jpg","takenAt":"2026-11-01T10:00:00.000Z",
             "createdAt":"2026-11-01T10:00:01.000Z","thumbKey":"g1/thumb/p1.jpg",
             "galleryId":"g1","contentHash":"abc","categoriesCsv":"风景","tagsCsv":"海边",
             "annoCount":1}"#,
        )
        .unwrap();
        assert_eq!(dto.object_key.as_deref(), Some("g1/2026/p1.jpg"));
        assert_eq!(dto.categories_csv.as_deref(), Some("风景"));
        assert_eq!(dto.anno_count, Some(1));
        let snake: PhotoDto = serde_json::from_str(
            r#"{"id":"p2","object_key":"g1/p2.jpg","thumb_key":null,"categories_csv":null}"#,
        )
        .unwrap();
        assert_eq!(snake.categories_csv, None);
        // 本地投影：object_key/thumb_key/categories_csv 按回包直写；本地无行跳过。
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[photo_row("p1", "g1/root/p1.jpg")])
            .await
            .unwrap();
        project_moved_photo(&pool, &dto).await.unwrap();
        let row = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
        assert_eq!(row.object_key.as_deref(), Some("g1/2026/p1.jpg"));
        assert_eq!(row.thumb_key.as_deref(), Some("g1/thumb/p1.jpg"));
        assert_eq!(row.categories_csv.as_deref(), Some("风景"));
        assert_eq!(row.album_id, None, "未涉及列不动（不回滚语义）");
        project_moved_photo(&pool, &snake).await.unwrap();
        assert!(db::photos::get_photo(&pool, "p2").await.unwrap().is_none());
    }

    /// 分类删侧本地收敛：同事务先清联结再删行；幂等 0 行不报错。
    #[tokio::test]
    async fn delete_category_local_clears_links_then_row() {
        let pool = pool().await;
        cache_categories(
            &pool,
            &[
                cat_dto("c1", "风景", None, 10, Some(2)),
                cat_dto("c2", "旅行", None, 20, None),
            ],
        )
        .await
        .unwrap();
        db::categories::link_category(&pool, "p1", "c1")
            .await
            .unwrap();
        db::categories::link_category(&pool, "p1", "c2")
            .await
            .unwrap();
        delete_category_local(&pool, "c1").await.unwrap();
        // c1 行消失、其联结清空；c2 行与联结不动。
        let ids: Vec<String> = local_categories(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert!(!ids.contains(&"c1".to_string()));
        assert!(ids.contains(&"c2".to_string()));
        let p1_cats = local_categories_by_photo(&pool, "p1").await.unwrap();
        assert_eq!(p1_cats.len(), 1);
        assert_eq!(p1_cats[0].id, "c2");
        // 二次删/删不存在：幂等不报错。
        delete_category_local(&pool, "c1").await.unwrap();
        delete_category_local(&pool, "ghost").await.unwrap();
    }

    /// 批量打标本地投影：unknown 集合跳过、其余幂等 link（服务端口径照抄，不超前）。
    #[tokio::test]
    async fn mark_projection_skips_unknown() {
        let pool = pool().await;
        cache_categories(&pool, &[cat_dto("c1", "风景", None, 10, None)])
            .await
            .unwrap();
        let ids = vec!["p1".to_string(), "p2".to_string(), "pX".to_string()];
        let unknown = vec!["pX".to_string()];
        // p1 新联结 1 行；p2 新联结 1 行；pX（unknown）跳过。
        assert_eq!(
            project_category_marks(&pool, "c1", &ids, &unknown)
                .await
                .unwrap(),
            2
        );
        let linked: Vec<String> = local_categories_by_photo(&pool, "p1")
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(linked, vec!["c1"]);
        // 幂等：二次投影 0 新行（INSERT OR IGNORE 复合 PK）。
        assert_eq!(
            project_category_marks(&pool, "c1", &ids, &unknown)
                .await
                .unwrap(),
            0
        );
        // unknown 局部文件不落本地联结（photo_categories 无 FK，不插 pX）。
        let px: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM photo_categories WHERE photo_id = 'pX'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(px, 0, "unknown id 不本地补 link");
        // 解单条：幂等，0 行不报错。
        db::categories::unlink_category(&pool, "p1", "c1")
            .await
            .unwrap();
        db::categories::unlink_category(&pool, "p1", "c1")
            .await
            .unwrap();
        assert!(local_categories_by_photo(&pool, "p1")
            .await
            .unwrap()
            .is_empty());
    }

    /// 标签缓存 + 照片标签投影：upsert+link 收敛；解绑回包剩余集合 upsert。
    #[tokio::test]
    async fn tag_cache_and_photo_tags_projection() {
        let pool = pool().await;
        cache_tags(
            &pool,
            &[tag_dto("t1", "海边", Some(1)), tag_dto("t2", "家庭", None)],
        )
        .await
        .unwrap();
        let listed = local_tags(&pool).await.unwrap();
        assert_eq!(
            listed.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["t2", "t1"],
            "按 name,id 保序（db 仓储口径）"
        );
        // add_photo_tags 本地段：回包全量 tags upsert+link（幂等）。
        let all = vec![
            tag_dto("t1", "海边", Some(1)),
            tag_dto("t2", "家庭", Some(1)),
        ];
        project_photo_tags(&pool, "p1", &all).await.unwrap();
        let by_photo = local_tags_by_photo(&pool, "p1").await.unwrap();
        assert_eq!(by_photo.len(), 2);
        // 二次同集合：0 重复（幂等）。
        project_photo_tags(&pool, "p1", &all).await.unwrap();
        assert_eq!(local_tags_by_photo(&pool, "p1").await.unwrap().len(), 2);
        // remove 本地段：unlink + 剩余集合 upsert（解绑后剩 t2）。
        db::tags::unlink_tag(&pool, "p1", "t1").await.unwrap();
        project_photo_tags(&pool, "p1", &[tag_dto("t2", "家庭", Some(0))])
            .await
            .unwrap();
        let remaining = local_tags_by_photo(&pool, "p1").await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "t2");
        // 标签删侧本地收敛：先清联结再删行，幂等。
        delete_tag_local(&pool, "t2").await.unwrap();
        assert!(local_tags_by_photo(&pool, "p1").await.unwrap().is_empty());
        assert_eq!(local_tags(&pool).await.unwrap().len(), 1);
        delete_tag_local(&pool, "t2").await.unwrap();
        delete_tag_local(&pool, "ghost").await.unwrap();
    }

    /// 标签清单/照片标签 DTO 双形态（List<Tag> 两种响应场景复用）。
    #[test]
    fn tag_dto_parses_both_cases() {
        let camel: Vec<TagDto> = serde_json::from_str(
            r#"[{"id":"t1","galleryId":"g1","name":"海边","createdAt":"2026-11-01T10:00:00.000Z","photoCount":3},
             {"id":"t2","galleryId":"g1","name":"家庭","createdAt":null,"photoCount":null}]"#,
        )
        .unwrap();
        assert_eq!(camel[0].gallery_id.as_deref(), Some("g1"));
        assert_eq!(camel[0].photo_count, Some(3));
        assert_eq!(camel[1].created_at, None);
        let snake: Vec<TagDto> = serde_json::from_str(
            r#"[{"id":"t3","gallery_id":"g1","name":"旅行","photo_count":0}]"#,
        )
        .unwrap();
        assert_eq!(snake[0].photo_count, Some(0), "0 计数显式解析");
        let empty: Vec<TagDto> = serde_json::from_str("[]").unwrap();
        assert!(empty.is_empty(), "空 List<Tag> 可解析");
    }
}
