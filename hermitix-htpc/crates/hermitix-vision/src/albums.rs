//! albums（M4-c，vision-albums-worker 施工）：图库相册=相册/智能分组/连拍浏览与管理。
//! 页面 vision.albums｜功能点 VIS-03/05/23｜契约锚点 albums 族（POST 回 200 非 201）+gallery/members 族。
//! D-VIS-03（已修复，SEC-01/bc3b231）：albums/{id}/photos GET 服务端已补属主校验
//! （缺失 404/非属主 403/属主 200，`VisionEndpoints.java:718-731`），客户端不本地补校验
//! 逻辑只如实呈现；D-VIS-02：删图库=DB 级联硬删无恢复（客户端加强确认二次提示）。
//! 批量操作（VIS-23）经相册成员增删+分类打标组合实现，服务端无批量端点禁臆造。
//!
//! 契约锚点（事实来源=docs/交付方案/领域细分/图片领域/契约盘点.md §3 十二列盘点表）：
//! - `GET /api/vision/albums`：List<Album{id,userId,name,createdAt,photoCount}> 全量无分页，
//!   ORDER BY created_at DESC、按 user_id 过滤（服务端口径，客户端不二次过滤）。
//! - `POST /api/vision/albums` body `{name}`：**Album 实体回 200 非 201**（create 落 AlbumDto）；
//!   name 必填 ≤255 字符、禁 csv 分隔符（`;;` 与单竖线）——本地先行拦截（同 media 分类空 name
//!   拦截范本口径：省一趟必然失败的往返，非禁臆造服务端校验）。
//! - `PUT /api/vision/albums/{id}` body `{name}`：rename 回 Album 实体（非 {ok}）；仅创建者可改，
//!   非属主服务端 403（net_to_vision → VisionError::Forbidden，客户端不本地判属主）。
//! - `DELETE /api/vision/albums/{id}`：**204 无体**（级联删 album_photo 链接；相册为逻辑集合
//!   不动物体）→ `delete_req::<Value>` 得 Ok(None) 即成功（detail 双形态分流口径）。
//! - `GET /api/vision/albums/{id}/photos`：List<Photo> 全量（album_photo JOIN）。**D-VIS-03
//!   已修复（SEC-01/bc3b231）**：服务端 handler 现先 findById 缺失 404、非属主 403
//!   （`VisionEndpoints.java:718-731`）后 listPhotos——属主隔离由服务端收口，客户端不本地
//!   补校验逻辑、只如实呈现（403→VisionError::Forbidden，404→VisionError::NotFound）。
//! - `POST /api/vision/albums/{id}/photos` body `{photoId}` 回
//!   `{albumId,photoId,alreadyLinked}`（uk_vision_album_photo 唯一索引+预查幂等）。
//! - `DELETE /api/vision/albums/{id}/photos/{photoId}`：**204 无体**。
//! - 图库族（galleries 为多用户共享容器，物理目录语义）：
//!   `GET /api/vision/galleries` List<Gallery{id,ownerId,name,prefix,createdAt,myRole}> 全量；
//!   `POST /api/vision/galleries` body `{name}` 回 200 Gallery 实体，同名 409
//!   （→ VisionError::Conflict 刷新重试），禁路径分隔符与 `..`（本地预检）；
//!   `PUT /api/vision/gallery/{id}` body `{name}`（name=父文件夹名物理联动，owner only）；
//!   `DELETE /api/vision/gallery/{id}` query `deleteFiles=false|true` 回
//!   `{deleted,filesDeleted:bool}`——**D-VIS-02**：
//!   DB 级联硬删（照片/批注/分类/标签/链接/成员全删）无恢复路径 → 客户端删库操作经
//!   `GalleryDeleteAck` 显式确认票据门（UI 二次提示后方可取票），doc 注明**不替代数据恢复**；
//!   `GET/POST /api/vision/gallery/{id}/members` List<GalleryMember{galleryId,userId,role}> /
//!   body `{userId,role}` 回 `{galleryId,userId,role}`（幂等 upsert；role∈owner/editor/viewer
//!   本地校验，越界服务端 422；owner only）；
//!   `DELETE /api/vision/gallery/{id}/members/{userId}` 回 `{removed,member}`（禁自移 owner=422）。
//! - VIS-23 批量操作：服务端无批量端点（**禁臆造**）→ 本模块提供 `PhotoSelection` 选择集
//!   （本地预检：空集/空白 id 拦截、保序去重）+ `run_batch` 逐条编排（串行、失败续跑、
//!   汇总 `BatchSummary`），经相册成员增删落地。
//!
//! 本地缓存镜像（14:26 裁决：服务端 MySQL+S3=唯一真相，本地 SQLite=缓存投影）：
//! albums 列表/照片归属经 db albums 仓储（upsert_albums/list_albums/clear_album_membership/
//! delete_album）投影；照片归属单列表达=photos.album_id（无 album 联结表，db-02 §3.3 口径）。

use std::collections::HashSet;
use std::future::Future;

use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{VisionClient, VisionError};
use crate::db;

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

/// VIS-23 批量编排内核：逐条（串行）调用 `op`，失败续跑并汇总。
/// 与具体业务无关（相册成员增删/分类打标组合均经此落地），便于单测注入失败。
pub async fn run_batch<F, Fut>(
    selection: &PhotoSelection,
    mut op: F,
) -> Result<BatchSummary, VisionError>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = Result<(), VisionError>>,
{
    let ids = selection.normalized()?;
    let mut outcomes: Vec<BatchOutcome> = Vec::with_capacity(ids.len());
    let mut ok = 0usize;
    let mut failed = 0usize;
    for id in ids {
        let error = op(id.clone()).await.err();
        if error.is_none() {
            ok += 1;
        } else {
            failed += 1;
        }
        outcomes.push(BatchOutcome {
            photo_id: id,
            error,
        });
    }
    Ok(BatchSummary {
        ok,
        failed,
        outcomes,
    })
}

/// VIS-23 批量加相册（逐条 add_album_photo；失败续跑汇总）。
pub async fn batch_add_to_album(
    client: &VisionClient,
    pool: &SqlitePool,
    album_id: &str,
    selection: &PhotoSelection,
) -> Result<BatchSummary, VisionError> {
    let album_id = album_id.to_string();
    run_batch(selection, move |photo_id: String| {
        let album_id = album_id.clone();
        async move {
            add_album_photo(client, pool, &album_id, &photo_id)
                .await
                .map(|_| ())
        }
    })
    .await
}

/// VIS-23 批量移出相册（逐条 remove_album_photo；失败续跑汇总）。
pub async fn batch_remove_from_album(
    client: &VisionClient,
    pool: &SqlitePool,
    album_id: &str,
    selection: &PhotoSelection,
) -> Result<BatchSummary, VisionError> {
    let album_id = album_id.to_string();
    run_batch(selection, move |photo_id: String| {
        let album_id = album_id.clone();
        async move {
            remove_album_photo(client, pool, &album_id, &photo_id).await?;
            Ok(())
        }
    })
    .await
}

/// albums GET：全量相册清单（服务端 user_id 过滤 + created_at DESC，客户端不二次过滤）。
pub async fn fetch_albums(client: &VisionClient) -> Result<Vec<AlbumDto>, VisionError> {
    client.get("/api/vision/albums", Queue::Interactive).await
}

/// albums POST：新建相册（**Album 实体回 200 非 201**，create 落 AlbumDto）。
/// name 本地先行拦截 → post_json → 回包实体同调用 upsert 落缓存（不回滚语义）。
pub async fn create_album(
    client: &VisionClient,
    pool: &SqlitePool,
    name: &str,
) -> Result<AlbumDto, VisionError> {
    let body = AlbumNameBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: AlbumDto = client
        .post_json("/api/vision/albums", &body, Queue::Interactive)
        .await?;
    cache_album(pool, &dto).await?;
    Ok(dto)
}

/// albums PUT：rename（回 Album 实体非 {ok}；仅创建者可改，非属主服务端 403→Forbidden）。
pub async fn rename_album(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
    name: &str,
) -> Result<AlbumDto, VisionError> {
    let body = AlbumNameBody {
        name: name.to_string(),
    };
    body.validate()?;
    let dto: AlbumDto = client
        .put_json(
            &format!("/api/vision/albums/{id}"),
            &body,
            Queue::Interactive,
        )
        .await?;
    cache_album(pool, &dto).await?;
    Ok(dto)
}

/// albums DELETE：204 无体（级联删 album_photo 链接；相册为逻辑集合不动物体）。
/// `delete_req -> Ok(None)`=204 契约内正常成功态（Some 非空体同样收敛为成功：删除语义幂等）。
/// 本地同调用收敛：同一事务内先 clear_album_membership（photos.album_id 置空）后
/// delete_album（幂等硬删，0 行=本地已不存在不报错）——镜像服务端收敛顺序（db-02 §3.3）。
pub async fn delete_album(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(&format!("/api/vision/albums/{id}"), Queue::Interactive)
        .await?;
    remove_album_local(pool, id).await
}

/// 相册删侧本地收敛（幂等：先清归属再删行，同事务保原子；0 行不报错）。
async fn remove_album_local(pool: &SqlitePool, id: &str) -> Result<(), VisionError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    db::albums::clear_album_membership(&mut *tx, id)
        .await
        .map_err(db_err)?;
    db::albums::delete_album(&mut *tx, id)
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// albums/{id}/photos GET：相册照片清单（List<Photo> 全量）。
/// **D-VIS-03 已修复（SEC-01/bc3b231）**：服务端 handler 现先 findById 缺失 404、非属主
/// 403（`VisionEndpoints.java:718-731`：`album.getUserId()!=userId` → FORBIDDEN「仅相册
/// 所有者可查看」）后 listPhotos。客户端纪律不变：**不本地补服务端校验逻辑**，只如实呈现
/// 返回内容（非属主经 net_to_vision → VisionError::Forbidden，缺失 → NotFound）。
pub async fn fetch_album_photos(
    client: &VisionClient,
    album_id: &str,
) -> Result<Vec<AlbumPhotoDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/albums/{album_id}/photos"),
            Queue::Interactive,
        )
        .await
}

/// albums/{id}/photos POST：加照片入相册（回 `{albumId,photoId,alreadyLinked}`；
/// uk_vision_album_photo 唯一索引+预查幂等，重复 add 回 alreadyLinked=true 不报错）。
/// 本地同调用投影：photos.album_id 单列回写（读原行→改字段→upsert，不回滚语义；
/// 本地无该照片行时跳过投影——服务端为真相，下次整批投影收敛）。
pub async fn add_album_photo(
    client: &VisionClient,
    pool: &SqlitePool,
    album_id: &str,
    photo_id: &str,
) -> Result<AlbumPhotoLinkDto, VisionError> {
    let body = AlbumPhotoAddBody {
        photo_id: photo_id.to_string(),
    };
    let dto: AlbumPhotoLinkDto = client
        .post_json(
            &format!("/api/vision/albums/{album_id}/photos"),
            &body,
            Queue::Interactive,
        )
        .await?;
    project_album_link(pool, photo_id, Some(album_id)).await?;
    Ok(dto)
}

/// albums/{id}/photos/{photoId} DELETE：204 无体（解链接；相册为逻辑集合不动物体）。
/// 本地同调用收敛：该照片行的 album_id 置空（仅当本地行仍指向该相册时，防误清新归属）。
pub async fn remove_album_photo(
    client: &VisionClient,
    pool: &SqlitePool,
    album_id: &str,
    photo_id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(
            &format!("/api/vision/albums/{album_id}/photos/{photo_id}"),
            Queue::Interactive,
        )
        .await?;
    project_album_unlink(pool, photo_id, album_id).await
}

/// 加照片入相册的本地投影（photos.album_id 回写；本地无行跳过）。
async fn project_album_link(
    pool: &SqlitePool,
    photo_id: &str,
    album_id: Option<&str>,
) -> Result<(), VisionError> {
    if let Some(mut row) = db::photos::get_photo(pool, photo_id)
        .await
        .map_err(db_err)?
    {
        row.album_id = album_id.map(str::to_string);
        db::photos::upsert_photos(pool, std::slice::from_ref(&row))
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// 移出相册的本地收敛（仅当本地行 album_id 仍指向该相册时置空；幂等 0 行不报错）。
async fn project_album_unlink(
    pool: &SqlitePool,
    photo_id: &str,
    album_id: &str,
) -> Result<(), VisionError> {
    if let Some(mut row) = db::photos::get_photo(pool, photo_id)
        .await
        .map_err(db_err)?
    {
        if row.album_id.as_deref() == Some(album_id) {
            row.album_id = None;
            db::photos::upsert_photos(pool, std::slice::from_ref(&row))
                .await
                .map_err(db_err)?;
        }
    }
    Ok(())
}

/// galleries GET：图库清单全量（List<Gallery>；成员 JOIN 按 created_at，服务端口径）。
pub async fn fetch_galleries(client: &VisionClient) -> Result<Vec<GalleryDto>, VisionError> {
    client
        .get("/api/vision/galleries", Queue::Interactive)
        .await
}

/// galleries POST：新建图库（Gallery 实体回 200；自动 owner 成员+.keep 哨兵；
/// name 本地预检（禁路径分隔符与 ..）；同名 409 → VisionError::Conflict 刷新重试）。
pub async fn create_gallery(client: &VisionClient, name: &str) -> Result<GalleryDto, VisionError> {
    let body = GalleryNameBody {
        name: name.to_string(),
    };
    body.validate()?;
    client
        .post_json("/api/vision/galleries", &body, Queue::Interactive)
        .await
}

/// gallery PUT：rename（name=父文件夹名物理联动，owner only；非 owner 403→Forbidden）。
/// 改名=服务端物理目录迁移，客户端只发请求不推演结果（同 category 物理 rename 纪律）。
pub async fn rename_gallery(
    client: &VisionClient,
    id: &str,
    name: &str,
) -> Result<GalleryDto, VisionError> {
    let body = GalleryNameBody {
        name: name.to_string(),
    };
    body.validate()?;
    client
        .put_json(
            &format!("/api/vision/gallery/{id}"),
            &body,
            Queue::Interactive,
        )
        .await
}

/// gallery DELETE：删图库（回 `{deleted,filesDeleted:bool}`）。
/// **D-VIS-02 留证**：DB 级联硬删（照片/批注/分类/标签/链接/成员全删）**无恢复路径**——
/// 本函数经 `GalleryDeleteAck` 显式确认票据门：调用方 UI 必须先二次提示用户再取票
/// （`GalleryDeleteAck::new`），旧版文案票据 `is_current()=false` 直接拒绝执行。
/// 纪律：确认门只是**确认加强，不替代数据恢复**（服务端 P0 增库级软删/恢复端点位前）。
/// D20 修复：`ack.files_deleted` 透传为 query `deleteFiles`（服务端
/// `VisionEndpoints.java:522` queryParams 实证）——票据上「连带物理清理文件」的
/// 用户决意必须上链路，否则服务端恒收 deleteFiles=false、只删 DB 行留孤儿文件。
/// 恒显式发送（true/false 两种都发）防默认值漂移，语义自决不自依赖服务端缺省。
pub async fn delete_gallery(
    client: &VisionClient,
    id: &str,
    ack: &GalleryDeleteAck,
) -> Result<GalleryDeleteResultDto, VisionError> {
    if !ack.is_current() {
        return Err(VisionError::Validation(
            "删库确认票据与当前提示文案版本不符（D-VIS-02：请重新确认后操作）".into(),
        ));
    }
    let files_flag = if ack.files_deleted { "true" } else { "false" };
    client
        .delete_req_query::<GalleryDeleteResultDto>(
            &format!("/api/vision/gallery/{id}"),
            &[("deleteFiles", files_flag)],
            Queue::Interactive,
        )
        .await
        .map(|r| r.expect("gallery DELETE 有体回包（Ok(None)=契约漂移，派工单口径按 unwrap 兜底）"))
}

/// gallery members GET：成员清单（List<GalleryMember{galleryId,userId,role}>，viewer+）。
pub async fn fetch_gallery_members(
    client: &VisionClient,
    gallery_id: &str,
) -> Result<Vec<GalleryMemberDto>, VisionError> {
    client
        .get(
            &format!("/api/vision/gallery/{gallery_id}/members"),
            Queue::Interactive,
        )
        .await
}

/// gallery members POST：成员 upsert（回 `{galleryId,userId,role}`；幂等 upsert 角色，
/// 重复 add 回既有角色不报错；role 本地校验，越界服务端 422；owner only→403）。
pub async fn upsert_gallery_member(
    client: &VisionClient,
    gallery_id: &str,
    user_id: &str,
    role: &str,
) -> Result<GalleryMemberDto, VisionError> {
    let body = GalleryMemberBody {
        user_id: user_id.to_string(),
        role: role.to_string(),
    };
    body.validate()?;
    client
        .post_json(
            &format!("/api/vision/gallery/{gallery_id}/members"),
            &body,
            Queue::Interactive,
        )
        .await
}

/// gallery members/{userId} DELETE：移成员（回 `{removed,member}`；禁自移 owner 服务端 422；
/// owner only→403）。
pub async fn remove_gallery_member(
    client: &VisionClient,
    gallery_id: &str,
    user_id: &str,
) -> Result<GalleryMemberRemoveDto, VisionError> {
    client
        .delete_req(
            &format!("/api/vision/gallery/{gallery_id}/members/{user_id}"),
            Queue::Interactive,
        )
        .await
        .map(|r| r.expect("member DELETE 有体回包（Ok(None)=契约漂移，按 unwrap 兜底）"))
}

/// AlbumDto → 缓存行（db albums 仓储两列）。
pub fn album_to_row(dto: &AlbumDto) -> db::albums::AlbumRow {
    db::albums::AlbumRow {
        id: dto.id.clone(),
        name: dto.name.clone(),
    }
}

/// 单相册投影落缓存（create/rename 回包同调用 upsert；幂等）。
pub async fn cache_album(pool: &SqlitePool, dto: &AlbumDto) -> Result<(), VisionError> {
    db::albums::upsert_albums(pool, &[album_to_row(dto)])
        .await
        .map_err(db_err)?;
    Ok(())
}

/// 相册整批投影（幂等 upsert；返回缓存行数）。
pub async fn cache_albums(pool: &SqlitePool, dtos: &[AlbumDto]) -> Result<usize, VisionError> {
    let rows: Vec<db::albums::AlbumRow> = dtos.iter().map(album_to_row).collect();
    let n = db::albums::upsert_albums(pool, &rows)
        .await
        .map_err(db_err)?;
    Ok(n as usize)
}

/// 相册读侧同步：服务端拉全量 → 落缓存镜像（返回缓存行数）。
pub async fn sync_albums(client: &VisionClient, pool: &SqlitePool) -> Result<usize, VisionError> {
    let dtos = fetch_albums(client).await?;
    cache_albums(pool, &dtos).await
}

/// 本地相册清单（首帧快照读；缓存投影，服务端为真相）。
pub async fn local_albums(pool: &SqlitePool) -> Result<Vec<db::albums::AlbumRow>, VisionError> {
    db::albums::list_albums(pool).await.map_err(db_err)
}

/// 本地相册照片（photos.album_id 单列投影读；排 deleted、置顶优先）。
pub async fn local_album_photos(
    pool: &SqlitePool,
    album_id: &str,
) -> Result<Vec<db::photos::PhotoBrief>, VisionError> {
    db::photos::list_by_album(pool, album_id)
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

    fn album_dto(id: &str, name: &str, photo_count: Option<i64>) -> AlbumDto {
        AlbumDto {
            id: id.to_string(),
            user_id: Some("u-1".to_string()),
            name: name.to_string(),
            created_at: Some("2026-11-01T10:00:00.000Z".to_string()),
            photo_count,
        }
    }

    fn photo_row(id: &str, album_id: Option<&str>) -> db::photos::PhotoRow {
        db::photos::PhotoRow {
            id: id.to_string(),
            object_key: Some(format!("vision/{id}.jpg")),
            file_size: Some(2048),
            width: Some(1920),
            height: Some(1080),
            format: Some("jpg".into()),
            taken_at: Some("2026-11-01T10:00:00.000Z".into()),
            thumb_key: Some(format!("thumb-{id}")),
            categories_csv: None,
            anno_count: 0,
            tags_csv: None,
            camera: None,
            lens: None,
            iso: None,
            aperture: None,
            shutter: None,
            gps: None,
            favorite: false,
            album_id: album_id.map(Into::into),
            description: None,
            deleted: false,
            deleted_at: None,
            purge_after: None,
        }
    }

    /// AlbumDto 双形态解析：camelCase 实测载荷 + snake_case 盘点列别名同收。
    #[tokio::test]
    async fn album_dto_parses_both_cases() {
        let camel: AlbumDto = serde_json::from_str(
            r#"{"id":"a1","userId":"u1","name":"旅行","createdAt":"2026-11-01T10:00:00.000Z","photoCount":3}"#,
        )
        .unwrap();
        assert_eq!(camel.id, "a1");
        assert_eq!(camel.user_id.as_deref(), Some("u1"));
        assert_eq!(camel.photo_count, Some(3));
        let snake: AlbumDto = serde_json::from_str(
            r#"{"id":"a2","user_id":"u1","name":"家庭","created_at":null,"photo_count":null}"#,
        )
        .unwrap();
        assert_eq!(snake.photo_count, None, "photoCount 可空");
        assert_eq!(snake.created_at, None);
    }

    /// 相册照片实体（List<Photo>）双形态解析（albums/{id}/photos GET；D-VIS-03 已修复属主 403）。
    #[tokio::test]
    async fn album_photo_dto_parses_both_cases() {
        let camel: Vec<AlbumPhotoDto> = serde_json::from_str(
            r#"[{"id":"p1","userId":"u1","objectKey":"vision/p1.jpg","fileSize":2048,
             "width":1920,"height":1080,"format":"jpg","takenAt":"2026-11-01T10:00:00.000Z",
             "createdAt":"2026-11-01T10:00:01.000Z","thumbKey":"thumb-p1","galleryId":"g1",
             "contentHash":"abc","categoriesCsv":"风景","tagsCsv":"海边","annoCount":2}]"#,
        )
        .unwrap();
        assert_eq!(camel.len(), 1);
        assert_eq!(camel[0].object_key.as_deref(), Some("vision/p1.jpg"));
        assert_eq!(camel[0].categories_csv.as_deref(), Some("风景"));
        assert_eq!(camel[0].anno_count, Some(2));
        let snake: Vec<AlbumPhotoDto> = serde_json::from_str(
            r#"[{"id":"p2","object_key":"vision/p2.jpg","file_size":10,"categories_csv":null,
             "tags_csv":null,"anno_count":0}]"#,
        )
        .unwrap();
        assert_eq!(snake[0].file_size, Some(10));
        assert_eq!(snake[0].anno_count, Some(0), "anno_count=0 显式值应解析");
    }

    /// 加照片回包 `{albumId,photoId,alreadyLinked}` 双形态（alreadyLinked 幂等语义）。
    #[tokio::test]
    async fn album_photo_link_dto_parses_both_cases() {
        let first: AlbumPhotoLinkDto =
            serde_json::from_str(r#"{"albumId":"a1","photoId":"p1","alreadyLinked":false}"#)
                .unwrap();
        assert_eq!(first.album_id, "a1");
        assert!(!first.already_linked);
        let again: AlbumPhotoLinkDto =
            serde_json::from_str(r#"{"album_id":"a1","photo_id":"p1","already_linked":true}"#)
                .unwrap();
        assert!(again.already_linked, "重复 add 幂等命中 uk 唯一索引");
        let no_flag: AlbumPhotoLinkDto =
            serde_json::from_str(r#"{"albumId":"a1","photoId":"p1"}"#).unwrap();
        assert!(
            !no_flag.already_linked,
            "alreadyLinked 缺失按 false（默认）"
        );
    }

    /// 相册 name 本地先行拦截：空/纯空白、超 255、csv 分隔符（;; 与单竖线）三条全覆盖。
    #[test]
    fn album_name_body_validation() {
        let ok = |name: &str| AlbumNameBody { name: name.into() }.validate();
        assert!(
            matches!(ok(""), Err(VisionError::Validation(_))),
            "空串拦截"
        );
        assert!(
            matches!(ok("   "), Err(VisionError::Validation(_))),
            "纯空白拦截"
        );
        assert!(
            matches!(ok("a;;b"), Err(VisionError::Validation(_))),
            ";; 拦截"
        );
        assert!(
            matches!(ok("a|b"), Err(VisionError::Validation(_))),
            "单竖线拦截"
        );
        assert!(
            matches!(ok(&"x".repeat(256)), Err(VisionError::Validation(_))),
            "超长拦截"
        );
        assert!(ok("2026 春游").is_ok(), "普通名放行");
        assert!(ok(&"x".repeat(255)).is_ok(), "255 字符边界放行");
        // 序列化形态：body 恒 {name}（无其他字段外溢）。
        assert_eq!(
            serde_json::to_value(AlbumNameBody {
                name: "旅行".into()
            })
            .unwrap(),
            serde_json::json!({"name": "旅行"})
        );
    }

    /// 图库 name 本地预检：空、路径分隔符（/ 与 \）、.. 三条（物理目录语义）。
    #[test]
    fn gallery_name_body_validation() {
        let ok = |name: &str| GalleryNameBody { name: name.into() }.validate();
        assert!(matches!(ok(""), Err(VisionError::Validation(_))));
        assert!(
            matches!(ok("a/b"), Err(VisionError::Validation(_))),
            "正斜杠拦截"
        );
        assert!(
            matches!(ok("a\\b"), Err(VisionError::Validation(_))),
            "反斜杠拦截"
        );
        assert!(
            matches!(ok(".."), Err(VisionError::Validation(_))),
            ".. 拦截"
        );
        assert!(
            matches!(ok("a..b"), Err(VisionError::Validation(_))),
            "含 .. 即拦截"
        );
        assert!(ok("家庭相册").is_ok(), "普通名放行");
        assert_eq!(
            serde_json::to_value(GalleryNameBody { name: "g".into() }).unwrap(),
            serde_json::json!({"name": "g"})
        );
    }

    /// 成员 body：userId 必填、role ∈ owner/editor/viewer（越界本地拦截）。
    #[test]
    fn gallery_member_body_role_bounds() {
        let ok = |user_id: &str, role: &str| {
            GalleryMemberBody {
                user_id: user_id.into(),
                role: role.into(),
            }
            .validate()
        };
        assert!(ok("u2", "owner").is_ok());
        assert!(ok("u2", "editor").is_ok());
        assert!(ok("u2", "viewer").is_ok());
        assert!(
            matches!(ok("", "owner"), Err(VisionError::Validation(_))),
            "空 userId 拦截"
        );
        assert!(
            matches!(ok("u2", "admin"), Err(VisionError::Validation(_))),
            "越界 role 拦截"
        );
        assert!(
            matches!(ok("u2", ""), Err(VisionError::Validation(_))),
            "空 role 拦截"
        );
        // 序列化形态：body 恒 {userId,role}（camelCase）。
        assert_eq!(
            serde_json::to_value(GalleryMemberBody {
                user_id: "u2".into(),
                role: "viewer".into(),
            })
            .unwrap(),
            serde_json::json!({"userId": "u2", "role": "viewer"})
        );
    }

    /// 删库回包双形态解析（`{deleted:bool,id,filesDeleted}` 与 `{deleted:id,filesDeleted}`）
    /// + 确认票据当前版本门。
    #[test]
    fn gallery_delete_result_and_ack() {
        let bool_form: GalleryDeleteResultDto =
            serde_json::from_str(r#"{"deleted":true,"id":"g1","filesDeleted":false}"#).unwrap();
        assert!(bool_form.deleted_ok());
        assert_eq!(bool_form.deleted_gallery_id(), Some("g1"));
        assert!(!bool_form.files_deleted);
        let id_form: GalleryDeleteResultDto =
            serde_json::from_str(r#"{"deleted":"g2","filesDeleted":true}"#).unwrap();
        assert!(id_form.deleted_ok());
        assert_eq!(id_form.deleted_gallery_id(), Some("g2"));
        assert!(id_form.files_deleted, "filesDeleted=true=连带物理清理对象");
        // 确认票据：当前版本可取、旧版本显式失效（D-VIS-02 确认加强不替代恢复）。
        let ack = GalleryDeleteAck::new(false);
        assert!(ack.is_current());
        let stale = GalleryDeleteAck {
            files_deleted: false,
            notice_version: GALLERY_DELETE_NOTICE_VERSION - 1,
        };
        assert!(!stale.is_current(), "旧版提示文案票据显式失效");
    }

    /// 移成员回包双形态解析（`{removed:bool,member}` 与 `{removed:member}`）。
    #[test]
    fn gallery_member_remove_dto_parses_both_cases() {
        let bool_form: GalleryMemberRemoveDto =
            serde_json::from_str(r#"{"removed":true,"member":"u2"}"#).unwrap();
        assert!(bool_form.removed_ok());
        assert_eq!(bool_form.removed_member(), Some("u2"));
        let id_form: GalleryMemberRemoveDto = serde_json::from_str(r#"{"removed":"u3"}"#).unwrap();
        assert!(id_form.removed_ok());
        assert_eq!(id_form.removed_member(), Some("u3"));
        // 空 id 形态收敛为未成立（禁把空串当成功）。
        let empty_id: GalleryMemberRemoveDto = serde_json::from_str(r#"{"removed":""}"#).unwrap();
        assert!(!empty_id.removed_ok());
    }

    /// 相册缓存投影往返：cache_albums → local_albums 可见；cache_album 幂等不增生。
    #[tokio::test]
    async fn cache_albums_projection_roundtrip() {
        let pool = pool().await;
        let dtos = vec![
            album_dto("a1", "2026 春游", Some(2)),
            album_dto("a2", "家庭", None),
        ];
        assert_eq!(cache_albums(&pool, &dtos).await.unwrap(), 2);
        let listed = local_albums(&pool).await.unwrap();
        assert_eq!(
            listed.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["a1", "a2"],
            "按 name,id 保序（db 仓储口径）"
        );
        // create/rename 回包同调用 upsert：幂等。
        cache_album(&pool, &album_dto("a1", "2026 春游改名", Some(3)))
            .await
            .unwrap();
        assert_eq!(local_albums(&pool).await.unwrap().len(), 2);
        assert_eq!(local_albums(&pool).await.unwrap()[0].name, "2026 春游改名");
    }

    /// 相册删侧本地收敛：同事务先清归属（photos.album_id 置空）再删行；幂等。
    #[tokio::test]
    async fn remove_album_local_clears_membership_then_row() {
        let pool = pool().await;
        cache_albums(
            &pool,
            &[album_dto("a1", "春游", None), album_dto("a2", "家庭", None)],
        )
        .await
        .unwrap();
        db::photos::upsert_photos(
            &pool,
            &[photo_row("p1", Some("a1")), photo_row("p2", Some("a2"))],
        )
        .await
        .unwrap();
        remove_album_local(&pool, "a1").await.unwrap();
        // 收敛后：相册行消失；该相册照片归属置空；其他相册归属不动。
        let ids: Vec<String> = local_albums(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert!(!ids.contains(&"a1".to_string()));
        assert!(ids.contains(&"a2".to_string()));
        let p1 = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
        assert!(p1.album_id.is_none(), "清归属后 album_id 置空");
        let p2 = db::photos::get_photo(&pool, "p2").await.unwrap().unwrap();
        assert_eq!(p2.album_id.as_deref(), Some("a2"), "他相册归属不动");
        assert!(local_album_photos(&pool, "a1").await.unwrap().is_empty());
        // 二次删/删不存在：幂等 0 行不报错。
        remove_album_local(&pool, "a1").await.unwrap();
        remove_album_local(&pool, "ghost").await.unwrap();
    }

    /// 加/移照片本地投影：album_id 回写；仅当仍指向该相册时置空（防误清新归属）。
    #[tokio::test]
    async fn album_link_projection_roundtrip() {
        let pool = pool().await;
        db::photos::upsert_photos(
            &pool,
            &[photo_row("p1", Some("a1")), photo_row("p2", Some("a2"))],
        )
        .await
        .unwrap();
        // 加：本地行 album_id 回写为 a1；本地无行（p9）跳过投影不报错。
        project_album_link(&pool, "p1", Some("a1")).await.unwrap();
        assert_eq!(
            db::photos::get_photo(&pool, "p1")
                .await
                .unwrap()
                .unwrap()
                .album_id
                .as_deref(),
            Some("a1")
        );
        project_album_link(&pool, "p9", Some("a1")).await.unwrap();
        assert!(db::photos::get_photo(&pool, "p9").await.unwrap().is_none());
        // 移：仍指向 a1 → 置空；指向别处（a2）的行不动（幂等防误清）。
        project_album_unlink(&pool, "p1", "a1").await.unwrap();
        assert!(db::photos::get_photo(&pool, "p1")
            .await
            .unwrap()
            .unwrap()
            .album_id
            .is_none());
        project_album_unlink(&pool, "p2", "a1").await.unwrap();
        assert_eq!(
            db::photos::get_photo(&pool, "p2")
                .await
                .unwrap()
                .unwrap()
                .album_id
                .as_deref(),
            Some("a2"),
            "移出 a1 时 a2 归属不动"
        );
        project_album_unlink(&pool, "p2", "a2").await.unwrap();
        assert!(db::photos::get_photo(&pool, "p2")
            .await
            .unwrap()
            .unwrap()
            .album_id
            .is_none());
        project_album_unlink(&pool, "ghost", "a1").await.unwrap();
    }

    /// 删库票据 files_deleted → query deleteFiles 透传（D20 回归直击）：
    /// mockito match_query 正则强制 query 必须含 deleteFiles=true/false——
    /// 修复前 URL 无 query，正则不中→501→Internal→测试失败。
    #[tokio::test]
    async fn delete_gallery_forwards_delete_files_flag() {
        use mockito::Matcher;
        for files in [true, false] {
            let mut server = mockito::Server::new_async().await;
            server
                .mock("DELETE", "/api/vision/gallery/g1")
                .match_query(Matcher::Regex(format!(
                    "deleteFiles={}",
                    if files { "true" } else { "false" }
                )))
                .with_status(200)
                .with_body(if files {
                    r#"{"code":"ok","message":"","traceId":"t1","data":{"deleted":"g1","filesDeleted":true}}"#
                } else {
                    r#"{"code":"ok","message":"","traceId":"t1","data":{"deleted":"g1","filesDeleted":false}}"#
                })
                .expect(1)
                .create();
            let client = VisionClient::connect(server.url().as_str()).await.unwrap();
            client
                .tokens()
                .apply("at-test".into(), None, 3600, None)
                .await;
            let ack = GalleryDeleteAck::new(files);
            let dto = delete_gallery(&client, "g1", &ack).await.unwrap();
            assert!(dto.deleted_ok());
            assert_eq!(dto.deleted_gallery_id(), Some("g1"));
            assert_eq!(dto.files_deleted, files, "回包 filesDeleted 与票据一致");
            // 旧版票据仍显式拒绝（不触网）。
            let stale = GalleryDeleteAck {
                files_deleted: files,
                notice_version: 0,
            };
            assert!(matches!(
                delete_gallery(&client, "g1", &stale).await.unwrap_err(),
                VisionError::Validation(_)
            ));
        }
    }

    /// VIS-23 编排：选择集预检（空集/空白 id 拒绝）+ 保序去重 + 失败续跑汇总。
    #[tokio::test]
    async fn batch_precheck_dedup_and_continue_on_failure() {
        // 预检：空集拒绝。
        assert!(matches!(
            run_batch(&PhotoSelection::new(vec![]), |_| async { Ok(()) })
                .await
                .unwrap_err(),
            VisionError::Validation(_)
        ));
        // 预检：空白 photoId 拒绝。
        assert!(matches!(
            run_batch(
                &PhotoSelection::new(vec!["p1".into(), "  ".into()]),
                |_| async { Ok(()) }
            )
            .await
            .unwrap_err(),
            VisionError::Validation(_)
        ));
        // 归一：保序去重（p2 重复只走一趟）。
        let sel = PhotoSelection::new(vec!["p1".into(), "p2".into(), "p1".into()]);
        assert_eq!(sel.normalized().unwrap(), vec!["p1", "p2"]);
        // 失败续跑：p2 失败不中断 p3；汇总计数+逐项结果。
        let sel = PhotoSelection::new(vec!["p1".into(), "p2".into(), "p3".into()]);
        let summary = run_batch(&sel, |id: String| async move {
            if id == "p2" {
                Err(VisionError::Forbidden)
            } else {
                Ok(())
            }
        })
        .await
        .unwrap();
        assert_eq!(summary.ok, 2);
        assert_eq!(summary.failed, 1);
        assert!(!summary.is_all_ok());
        assert_eq!(summary.outcomes.len(), 3, "逐项结果保留顺序");
        assert!(summary.outcomes[0].is_ok());
        assert!(!summary.outcomes[1].is_ok());
        assert!(matches!(
            summary.outcomes[1].error,
            Some(VisionError::Forbidden)
        ));
        assert!(summary.outcomes[2].is_ok());
        assert_eq!(summary.outcomes[2].photo_id, "p3");
        // 全成功汇总。
        let all = run_batch(&sel, |_| async { Ok(()) }).await.unwrap();
        assert!(all.is_all_ok());
        assert_eq!((all.ok, all.failed), (3, 0));
    }
}
