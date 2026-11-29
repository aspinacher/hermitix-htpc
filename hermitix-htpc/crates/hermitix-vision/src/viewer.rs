//! viewer（M4-c，vision-lib-worker 施工）：查看器=缩放/平移/旋转/批注/信息面板。
//! 页面 vision.viewer｜功能点 VIS-11/12/21/22｜契约锚点 annotations 端点族+
//! photo/{id} 聚合详情+thumb presign JSON+original 裸字节（VISION-05 走 client::stream_get）。
//! 缩略图/原图批量字节经 net::download::DownloadEngine（全域唯一下载实现，B1）；
//! 旋转/翻转为客户端视图态（VIS-12 实证客户端侧，无服务端写端点，禁臆造）；
//! EXIF 六列+favorite 本地列经 db photos 仓储承接；VIS-16 解说兜底源=annotations（T-VIS-05）。
//!
//! 【施工展开口径（契约盘点 §3 为唯一事实来源；与 04 旧稿冲突以盘点为准）】
//! - photo/{id} GET 回聚合 `{photo,categories[],annotations[]}`（读隔离 viewer+）；
//!   回包**无 description 字段**（T-VIS-05 实证）→ VIS-16 解说兜底源=annotations 全文。
//! - thumb GET 回 presign JSON `{photoId,thumb,url,expiresInSeconds}`（TTL 900s；
//!   **禁按 jpeg 二进制解析**，04 旧稿作废 T-VIS-01）；full=true 回原图 presign；
//!   无 thumb 回落 objectKey。字节拉取双轨：批量=presign URL + DownloadEngine（B1），
//!   单张原图流式=client.stream_get（VISION-05 raw octet-stream；chunk 回调为同步
//!   FnMut、禁在闭包内 await——边收边写的 File 句柄方案归调用方按需自建）。
//! - 批注 CRUD：region **平铺归一化 0..1 四字段**（禁嵌套 {x,y,w,h}，T-VIS-01）；
//!   POST photo/{id}/annotations（body ≤60000 字节本地预检）；GET 回 {items:[]}；
//!   PUT annotation/{id} **仅 body 可改、region 不可改**（body struct 只放 body 字段，
//!   从结构上禁传 region）；DELETE annotation/{id}=204 无体（Ok(None)=正常成功态）。
//!   本地缓存经 db annotations 仓储（insert/update/soft_delete/list_by_photo；
//!   payload=JSON {body,region 四字段}）。
//! - VIS-12 旋转/翻转=客户端视图态：盘点 photo 写端点族（convert/move/upload）无
//!   transform 动作——禁臆造写端点；会话态仅存于 ViewerTransform，刷新即重置。
//! - 信息面板：EXIF 六列 + favorite 服务端不承载（T-VIS-04；update_exif/set_favorite
//!   承接本地写真）。

use std::path::Path;
use std::sync::Arc;

use hermitix_net::download::{DownloadEngine, DownloadId, DownloadPriority, DownloadTask};
use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{VisionClient, VisionError};
use crate::db;
use crate::timeline::PhotoDto;

/// sqlx 错误 → VisionError（DB 层失败归一 Internal，透传原文供排障；media 范本同口径）。
pub fn db_err(e: sqlx::Error) -> VisionError {
    VisionError::Internal(e.to_string())
}

/// thumb presign TTL 契约值 900s（盘点 thumb 行；客户端只读展示，不回写缓存）。
pub const THUMB_TTL_SECONDS: i64 = 900;

/// 批注 body 上限 60000 字节（盘点 annotations POST 行载明；本地预检口径）。
pub const MAX_ANNOTATION_BODY_BYTES: usize = 60_000;

/// 分类精简 DTO（photo/{id} 聚合详情的 categories[] 元素；盘点 categories 行字段集
/// {id,userId,name,color,sort,createdAt,photoCount} 中取 viewer 消费列）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoCategoryDto {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub sort: Option<i64>,
}

/// Annotation DTO（盘点 annotations POST 行：平铺实体 10 列）。
/// region 为**平铺归一化 0..1 四字段**（04 旧稿嵌套 {x,y,w,h} 记载作废，T-VIS-01）；
/// 命名双轨（camelCase rename_all + 逐字段 alias snake_case 同收）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationDto {
    pub id: String,
    #[serde(default, alias = "photo_id")]
    pub photo_id: String,
    #[serde(default, alias = "user_id")]
    pub user_id: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default, alias = "region_x")]
    pub region_x: f64,
    #[serde(default, alias = "region_y")]
    pub region_y: f64,
    #[serde(default, alias = "region_w")]
    pub region_w: f64,
    #[serde(default, alias = "region_h")]
    pub region_h: f64,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
    #[serde(default, alias = "updated_at")]
    pub updated_at: Option<String>,
}

/// annotations GET 回包（盘点：data=`{items:[Annotation]}`）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AnnotationsPageDto {
    #[serde(default)]
    pub items: Vec<AnnotationDto>,
}

/// photo/{id} 聚合详情回包（盘点 photo/{id} 行：data=`{photo,categories[],annotations[]}`）。
/// **无 description 字段**（T-VIS-05 实证）——解说兜底源=annotations 全文。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PhotoDetailDto {
    pub photo: PhotoDto,
    #[serde(default)]
    pub categories: Vec<PhotoCategoryDto>,
    #[serde(default)]
    pub annotations: Vec<AnnotationDto>,
}

/// thumb presign 回包（盘点 thumb 行：data=`{photoId,thumb,url,expiresInSeconds}`，
/// presign JSON **非 jpeg 二进制**（T-VIS-01）；TTL 900s；无 thumb 回落 objectKey）。
/// D22 修复：`thumb` 字段服务端实证为**布尔**（`VisionEndpoints.java:652`
/// `out.put("thumb", p.getThumbKey() != null && !p.getThumbKey().isBlank())`）——
/// 原读成 `Option<String>`（缩略图对象键）是对服务端响应的误读，真实联调时
/// serde「invalid type: boolean」恒解析失败（thumb presign 全链断）：
/// `thumb=true` → url 指向 thumbKey；`false` → 已回落 objectKey（648 行 key 三选一）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbPresignDto {
    #[serde(default, alias = "photo_id")]
    pub photo_id: Option<String>,
    /// 是否存在缩略图键（true=url 为 thumbKey 直链；false=已回落 objectKey）。
    #[serde(default)]
    pub thumb: Option<bool>,
    /// presign 直链（带签名查询参数；**禁入日志**，走 net::download::safe_url_for_log）。
    pub url: String,
    #[serde(default, alias = "expires_in_seconds")]
    pub expires_in_seconds: Option<i64>,
}

impl ThumbPresignDto {
    /// url 是否指向缩略图键（None/缺失=保守按 objectKey 处理，与 648 行回落语义一致）。
    pub fn is_thumb_key(&self) -> bool {
        self.thumb.unwrap_or(false)
    }
}

/// 批注新建请求体（POST photo/{id}/annotations；region 平铺归一化 0..1 四字段）。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationCreateBody {
    pub body: String,
    pub region_x: f64,
    pub region_y: f64,
    pub region_w: f64,
    pub region_h: f64,
}

impl AnnotationCreateBody {
    /// 本地预检（客户端构造态边界自检，非服务端校验补偿）：
    /// - body ≤60000 字节（盘点载明上限；超限服务端 422，先行拦截省往返）；
    /// - region 四值归一化 0..=1（契约口径；防越界坐标落缓存/服务端）。
    pub fn validate(&self) -> Result<(), VisionError> {
        if self.body.len() > MAX_ANNOTATION_BODY_BYTES {
            return Err(VisionError::Validation(format!(
                "批注正文超限（{} > {MAX_ANNOTATION_BODY_BYTES} 字节；盘点 annotations POST 行）",
                self.body.len()
            )));
        }
        for (k, v) in [
            ("regionX", self.region_x),
            ("regionY", self.region_y),
            ("regionW", self.region_w),
            ("regionH", self.region_h),
        ] {
            if !(0.0..=1.0).contains(&v) {
                return Err(VisionError::Validation(format!(
                    "批注 {k} 越界（归一化 0..1，实测 {v}）"
                )));
            }
        }
        Ok(())
    }

    /// payload JSON（本地 annotations 缓存行 payload：body + 平铺 region 四字段）。
    pub fn payload_json(&self) -> String {
        serde_json::json!({
            "body": self.body,
            "regionX": self.region_x,
            "regionY": self.region_y,
            "regionW": self.region_w,
            "regionH": self.region_h,
        })
        .to_string()
    }
}

/// 批注更新请求体（PUT annotation/{id}；盘点：**仅 body 可改，region 不可改**——
/// 本结构体只放 body 字段，从结构上禁传 region；updated_at 由服务端置位）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnnotationUpdateBody {
    pub body: String,
}

/// 本地批注行视图（payload JSON → body/region 平铺；读侧展示用）。
/// 非法 JSON/缺字段容错（body=None、region 归零——缓存垃圾行不炸读取侧）。
#[derive(Debug, Clone, PartialEq)]
pub struct LocalAnnotation {
    pub id: String,
    pub body: Option<String>,
    pub region_x: f64,
    pub region_y: f64,
    pub region_w: f64,
    pub region_h: f64,
}

impl LocalAnnotation {
    pub fn from_row(row: &db::annotations::AnnotationRow) -> Self {
        let v: Option<serde_json::Value> = serde_json::from_str(&row.payload).ok();
        let num = |k: &str| {
            v.as_ref()
                .and_then(|v| v.get(k))
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0)
        };
        LocalAnnotation {
            id: row.id.clone(),
            body: v
                .as_ref()
                .and_then(|v| v.get("body"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
            region_x: num("regionX"),
            region_y: num("regionY"),
            region_w: num("regionW"),
            region_h: num("regionH"),
        }
    }
}

/// VIS-11：photo 聚合详情（盘点 photo/{id} 行；读隔离 viewer+，403 经 client 归一）。
pub async fn fetch_detail(client: &VisionClient, id: &str) -> Result<PhotoDetailDto, VisionError> {
    client
        .get(&format!("/api/vision/photo/{id}"), Queue::Interactive)
        .await
}

/// VIS-11：缩略图/原图 presign（full=false 缩略图、true 原图；TTL 900s；
/// **禁按 jpeg 二进制解析**（T-VIS-01）——字节拉取见 submit_byte_download/stream_original）。
pub async fn fetch_thumb_presign(
    client: &VisionClient,
    id: &str,
    full: bool,
) -> Result<ThumbPresignDto, VisionError> {
    let path = format!("/api/vision/photo/{id}/thumb");
    if full {
        client
            .get_query(&path, &[("full", "true")], Queue::Interactive)
            .await
    } else {
        client.get(&path, Queue::Interactive).await
    }
}

/// presign URL → DownloadEngine 任务提交（B1：缩略图/原图批量字节全域唯一下载实现；
/// 先取 presign（full=true 原图）再 submit；调用方持引擎 Arc 轮询 status 观察进度）。
pub async fn submit_byte_download(
    client: &VisionClient,
    engine: &Arc<DownloadEngine>,
    photo_id: &str,
    dest: &Path,
    full: bool,
    sha256_expect: Option<String>,
) -> Result<DownloadId, VisionError> {
    let presign = fetch_thumb_presign(client, photo_id, full).await?;
    let mut task = DownloadTask::new(
        presign.url,
        dest.to_path_buf(),
        DownloadPriority::Interactive,
    );
    task.sha256_expect = sha256_expect;
    Ok(engine.submit(task).await)
}

/// VISION-05 单张原图流式读取（盘点 original 行：raw octet-stream 绕过信封；
/// client.stream_get 逐 chunk 回调）。缓冲累积后返回（chunk 回调为同步 FnMut，
/// 闭包内禁 await——边收边写的 File 句柄方案归调用方按需自建）。
pub async fn stream_original<F>(
    client: &VisionClient,
    photo_id: &str,
    mut on_progress: F,
) -> Result<Vec<u8>, VisionError>
where
    F: FnMut(u64, u64),
{
    let mut buf: Vec<u8> = Vec::new();
    client
        .stream_get(
            &format!("/api/vision/photo/{photo_id}/original"),
            |done, total, chunk| {
                buf.extend_from_slice(chunk);
                on_progress(done, total);
                Ok(())
            },
        )
        .await?;
    Ok(buf)
}

/// 流式落盘参考实现（stream_original + tokio::fs 整写 dest；返回字节数）。
pub async fn stream_original_to_file<F>(
    client: &VisionClient,
    photo_id: &str,
    dest: &Path,
    on_progress: F,
) -> Result<u64, VisionError>
where
    F: FnMut(u64, u64),
{
    let bytes = stream_original(client, photo_id, on_progress).await?;
    tokio::fs::write(dest, &bytes)
        .await
        .map_err(|e| VisionError::Internal(format!("原图落盘失败: {e}")))?;
    Ok(bytes.len() as u64)
}

/// VIS-21：新建批注（body ≤60000 + region 0..1 本地预检 → POST →
/// 回包 Annotation 实体 upsert 落本地缓存；不回滚语义同族）。
pub async fn create_annotation(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
    body: &AnnotationCreateBody,
) -> Result<AnnotationDto, VisionError> {
    body.validate()?;
    let dto: AnnotationDto = client
        .post_json(
            &format!("/api/vision/photo/{photo_id}/annotations"),
            body,
            Queue::Interactive,
        )
        .await?;
    cache_annotation(pool, &dto).await?;
    Ok(dto)
}

/// VIS-21/16：批注清单（服务端 GET；回 {items:[]}）。
pub async fn list_annotations(
    client: &VisionClient,
    photo_id: &str,
) -> Result<Vec<AnnotationDto>, VisionError> {
    let page: AnnotationsPageDto = client
        .get(
            &format!("/api/vision/photo/{photo_id}/annotations"),
            Queue::Interactive,
        )
        .await?;
    Ok(page.items)
}

/// VIS-21：改批注 body（PUT；**仅 body 可改**；服务端先写 → 本地 update 幂等）。
pub async fn update_annotation(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
    body: &AnnotationUpdateBody,
) -> Result<AnnotationDto, VisionError> {
    let dto: AnnotationDto = client
        .put_json(
            &format!("/api/vision/annotation/{id}"),
            body,
            Queue::Interactive,
        )
        .await?;
    cache_annotation(pool, &dto).await?;
    Ok(dto)
}

/// VIS-21：删批注（DELETE；盘点：204 无体=正常成功态 → Ok(None)；
/// 本地同调用软删收敛，幂等 0 行不报错）。
pub async fn delete_annotation(
    client: &VisionClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<(), VisionError> {
    let _: Option<serde_json::Value> = client
        .delete_req(&format!("/api/vision/annotation/{id}"), Queue::Interactive)
        .await?;
    db::annotations::soft_delete_annotation(pool, id)
        .await
        .map_err(db_err)?;
    Ok(())
}

/// VIS-21/22：本地批注缓存清单（断网可读；payload 解析为行视图）。
pub async fn local_annotations(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Vec<LocalAnnotation>, VisionError> {
    let rows = db::annotations::list_by_photo(pool, photo_id)
        .await
        .map_err(db_err)?;
    Ok(rows.iter().map(LocalAnnotation::from_row).collect())
}

/// Annotation 实体 → 本地缓存行（kind="text"；payload={body,region 四字段}）。
/// insert 幂等：本地已有同 id 行时转 update（db insert 主键冲突会报错，故先查）。
async fn cache_annotation(pool: &SqlitePool, dto: &AnnotationDto) -> Result<(), VisionError> {
    let payload = serde_json::json!({
        "body": dto.body,
        "regionX": dto.region_x,
        "regionY": dto.region_y,
        "regionW": dto.region_w,
        "regionH": dto.region_h,
    })
    .to_string();
    if db::annotations::get_annotation(pool, &dto.id)
        .await
        .map_err(db_err)?
        .is_some()
    {
        db::annotations::update_annotation(pool, &dto.id, "text", &payload)
            .await
            .map_err(db_err)?;
    } else {
        db::annotations::insert_annotation(pool, &dto.id, &dto.photo_id, "text", &payload)
            .await
            .map_err(db_err)?;
    }
    Ok(())
}

/// VIS-16 解说兜底（T-VIS-05：captions 端点服务端缺失，04 §1.5 已显式接受兜底）：
/// 详情 DTO 的 annotations body 全文（photo 详情回包无 description 字段，实证）；
/// 空 body（纯空白）跳过。
pub fn captions_from_detail(detail: &PhotoDetailDto) -> Vec<String> {
    detail
        .annotations
        .iter()
        .filter_map(|a| a.body.clone().filter(|b| !b.trim().is_empty()))
        .collect()
}

/// payload → 批注正文（本地缓存 captions 兜底；非法 JSON/缺字段/空白 → None）。
pub fn body_from_payload(payload: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(payload).ok()?;
    v.get("body")?
        .as_str()
        .map(str::to_string)
        .filter(|b| !b.trim().is_empty())
}

/// 本地解说兜底读（断网放映/查看器消费；annotations 升序拼接）。
pub async fn local_captions(pool: &SqlitePool, photo_id: &str) -> Result<Vec<String>, VisionError> {
    let rows = db::annotations::list_by_photo(pool, photo_id)
        .await
        .map_err(db_err)?;
    Ok(rows
        .iter()
        .filter_map(|r| body_from_payload(&r.payload))
        .collect())
}

/// 缩放倍率下限（客户端视图态边界；UI 捏合/滚轮承载）。
pub const MIN_ZOOM: f32 = 0.25;

/// 缩放倍率上限（客户端视图态边界）。
pub const MAX_ZOOM: f32 = 8.0;

/// VIS-12 旋转/翻转/缩放/平移=**客户端视图态**（盘点实证：photo 写端点族
/// convert/move/upload 均无 transform 动作——禁臆造写端点）。
/// 会话态仅存于本结构体（刷新即重置；不同步服务端）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewerTransform {
    /// 旋转角度（0/90/180/270；90° 步进归一）。
    pub rotation_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    /// 缩放倍率（1.0=原尺寸；UI 捏合/滚轮承载，clamp [MIN_ZOOM, MAX_ZOOM]）。
    pub zoom: f32,
    /// 平移偏移（缩放后平移；视野比钳制归 UI 渲染层，本结构只累加）。
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for ViewerTransform {
    fn default() -> Self {
        Self::identity()
    }
}

impl ViewerTransform {
    /// 初始视图态（无旋转/翻转/缩放/平移）。
    pub const fn identity() -> Self {
        ViewerTransform {
            rotation_deg: 0,
            flip_h: false,
            flip_v: false,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    /// 顺时针 90°（旋转态 90° 步进归一 %360）。
    pub fn rotate_cw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 90) % 360;
    }

    /// 逆时针 90°。
    pub fn rotate_ccw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 270) % 360;
    }

    pub fn toggle_flip_h(&mut self) {
        self.flip_h = !self.flip_h;
    }

    pub fn toggle_flip_v(&mut self) {
        self.flip_v = !self.flip_v;
    }

    /// 缩放（倍率连乘；clamp [MIN_ZOOM, MAX_ZOOM]）。
    /// D21：非有限倍率（NaN/±inf：UI 捏合 0/0 除算等病态输入可达）整体 no-op——
    /// `f32::clamp` 对 NaN 输入返回 NaN（min<=max 断言不救 NaN），一次 NaN 即
    /// 永久污染 zoom 后续全部连乘；inf 则越过钳制语义破坏边界纪律。
    pub fn zoom_by(&mut self, factor: f32) {
        if !factor.is_finite() {
            return;
        }
        let next = self.zoom * factor;
        if next.is_finite() {
            self.zoom = next.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    /// 平移（累加偏移；边界钳制归 UI 渲染层）。
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.pan_x += dx;
        self.pan_y += dy;
    }

    /// 复位（旋转/翻转/缩放/平移全清；VIS-12 会话态重置口）。
    pub fn reset(&mut self) {
        *self = Self::identity();
    }
}

/// 信息面板数据（EXIF 六列 + favorite + 尺寸/拍摄时间；db photos 仓储承接，
/// 服务端不承载 EXIF 详表 T-VIS-04）。
#[derive(Debug, Clone, PartialEq)]
pub struct PhotoInfoPanel {
    pub id: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub file_size: Option<i64>,
    pub format: Option<String>,
    pub taken_at: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<i64>,
    pub aperture: Option<String>,
    pub shutter: Option<String>,
    pub gps: Option<String>,
    pub favorite: bool,
}

/// 信息面板读（get_photo 全列投影；缓存 miss 返 None=调用方需先 refresh/回源）。
pub async fn load_info_panel(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<Option<PhotoInfoPanel>, VisionError> {
    let row = db::photos::get_photo(pool, photo_id)
        .await
        .map_err(db_err)?;
    Ok(row.map(|r| PhotoInfoPanel {
        id: r.id,
        width: r.width,
        height: r.height,
        file_size: r.file_size,
        format: r.format,
        taken_at: r.taken_at,
        camera: r.camera,
        lens: r.lens,
        iso: r.iso,
        aperture: r.aperture,
        shutter: r.shutter,
        gps: r.gps,
        favorite: r.favorite,
    }))
}

/// EXIF 六列本地写（VIS-31 客户端本地解析口径，服务端不承载 T-VIS-04；
/// db photos 仓储承接 update_exif）。不存在 id 返 0 行。
pub async fn write_exif_local(
    pool: &SqlitePool,
    photo_id: &str,
    exif: &db::photos::ExifWrite,
) -> Result<u64, VisionError> {
    db::photos::update_exif(pool, photo_id, exif)
        .await
        .map_err(db_err)
}

/// favorite 本地置顶切换（服务端无 favorite 实证、不同步；信息面板即骗 UI 态，
/// db photos 仓储承接 set_favorite）。不存在 id 返 0 行。
pub async fn set_favorite_local(
    pool: &SqlitePool,
    photo_id: &str,
    favorite: bool,
) -> Result<u64, VisionError> {
    db::photos::set_favorite(pool, photo_id, favorite)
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

    fn photo_row(id: &str) -> db::photos::PhotoRow {
        db::photos::PhotoRow {
            id: id.to_string(),
            object_key: Some(format!("vision/{id}.jpg")),
            file_size: Some(2048),
            width: Some(1920),
            height: Some(1080),
            format: Some("jpg".to_string()),
            taken_at: Some("2026-11-01T10:00:00.000Z".to_string()),
            thumb_key: Some(format!("thumb-{id}")),
            categories_csv: None,
            anno_count: 1,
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

    /// Annotation DTO 双轨：region 平铺归一化 0..1 四字段（camelCase + snake alias 同收）；
    /// 缺省 region 归零、时间列可空。
    #[tokio::test]
    async fn annotation_dto_parses_flat_region_both_cases() {
        let camel: AnnotationDto = serde_json::from_str(
            r#"{"id":"a1","photoId":"p1","userId":"u1","body":"海边落日","regionX":0.1,"regionY":0.2,
                "regionW":0.3,"regionH":0.4,"createdAt":"2026-11-01T10:00:00.000Z",
                "updatedAt":"2026-11-01T10:00:00.000Z"}"#,
        )
        .unwrap();
        assert_eq!(camel.id, "a1");
        assert_eq!(camel.photo_id, "p1");
        assert_eq!(camel.body.as_deref(), Some("海边落日"));
        assert_eq!(camel.region_x, 0.1);
        assert_eq!(camel.region_y, 0.2);
        assert_eq!(camel.region_w, 0.3);
        assert_eq!(camel.region_h, 0.4);
        let snake: AnnotationDto = serde_json::from_str(
            r#"{"id":"a2","photo_id":"p1","body":"raw","region_x":0.5,"region_y":0.5,
                "region_w":0.25,"region_h":0.25}"#,
        )
        .unwrap();
        assert_eq!(snake.region_w, 0.25);
        assert_eq!(snake.region_h, 0.25);
        assert!(snake.user_id.is_none() && snake.created_at.is_none());
        // 缺省 region/body：零值/None（服务端字段可缺）。
        let bare: AnnotationDto = serde_json::from_str(r#"{"id":"a3","photoId":"p1"}"#).unwrap();
        assert_eq!(bare.region_x, 0.0);
        assert!(bare.body.is_none());
    }

    /// photo/{id} 聚合详情：{photo,categories[],annotations[]}；无 description 字段
    /// （T-VIS-05 实证——缺省不影响解析）。
    #[tokio::test]
    async fn photo_detail_dto_parses_aggregate() {
        let raw = r##"{"photo":{"id":"p1","objectKey":"vision/a.jpg","fileSize":2048,
                "takenAt":"2026-11-01T09:30:00.000Z","thumbKey":"thumb-p1","annoCount":1},
            "categories":[{"id":"c1","name":"旅行","color":"#f00","sort":2},
                {"id":"c2","name":"家庭"}],
            "annotations":[{"id":"a1","photoId":"p1","body":"解说一","regionX":0,"regionY":0,
                "regionW":1,"regionH":1}]}"##;
        let detail: PhotoDetailDto = serde_json::from_str(raw).expect("聚合详情应可解析");
        assert_eq!(detail.photo.id, "p1");
        assert_eq!(detail.photo.object_key.as_deref(), Some("vision/a.jpg"));
        assert_eq!(detail.categories.len(), 2);
        assert_eq!(detail.categories[0].name.as_deref(), Some("旅行"));
        assert_eq!(detail.categories[0].color.as_deref(), Some("#f00"));
        assert!(detail.categories[1].color.is_none(), "可选列可缺");
        assert_eq!(detail.annotations.len(), 1);
        assert_eq!(detail.annotations[0].body.as_deref(), Some("解说一"));
    }

    /// thumb presign 回包：camelCase 四字段 + snake alias；TTL 900s 读数（只读）。
    /// D22：`thumb` 服务端实证为布尔（thumbKey 存在性=url 直链指向），非对象键串。
    #[tokio::test]
    async fn thumb_presign_dto_parses() {
        let camel: ThumbPresignDto = serde_json::from_str(
            r#"{"photoId":"p1","thumb":true,"url":"https://s3.example/b/k?sig=SECRET",
                "expiresInSeconds":900}"#,
        )
        .unwrap();
        assert_eq!(camel.photo_id.as_deref(), Some("p1"));
        assert_eq!(camel.thumb, Some(true));
        assert!(camel.is_thumb_key(), "thumb=true=url 指向 thumbKey");
        assert!(camel.url.contains("X-Amz") || camel.url.contains("sig=SECRET"));
        assert_eq!(camel.expires_in_seconds, Some(900));
        assert!(camel.expires_in_seconds.unwrap_or(0) <= THUMB_TTL_SECONDS);
        let snake: ThumbPresignDto = serde_json::from_str(
            r#"{"photo_id":"p1","thumb":false,"url":"https://s3.example/b/k2?sig=X",
                "expires_in_seconds":900}"#,
        )
        .unwrap();
        assert_eq!(snake.photo_id.as_deref(), Some("p1"));
        assert_eq!(snake.expires_in_seconds, Some(THUMB_TTL_SECONDS));
        assert!(!snake.is_thumb_key(), "thumb=false=url 已回落 objectKey");
        // 字段缺失按保守回落（false）不炸。
        let bare: ThumbPresignDto =
            serde_json::from_str(r#"{"url":"https://s3.example/b/k3?sig=X"}"#).unwrap();
        assert_eq!(bare.thumb, None);
        assert!(!bare.is_thumb_key());
    }

    /// 新建请求体 serde（camelCase region 四字段）+ 本地预检两边界（body 上限/region 0..1）。
    #[tokio::test]
    async fn annotation_create_body_serde_and_validate() {
        let body = AnnotationCreateBody {
            body: "标注一".into(),
            region_x: 0.25,
            region_y: 0.5,
            region_w: 0.5,
            region_h: 0.25,
        };
        assert_eq!(
            serde_json::to_value(&body).unwrap(),
            serde_json::json!({
                "body": "标注一",
                "regionX": 0.25, "regionY": 0.5, "regionW": 0.5, "regionH": 0.25
            }),
            "region 平铺四字段（禁嵌套 {{x,y,w,h}}）"
        );
        assert!(body.validate().is_ok());
        // payload JSON（本地缓存行）含 body + 平铺 region。
        let payload: serde_json::Value = serde_json::from_str(&body.payload_json()).unwrap();
        assert_eq!(payload["body"], "标注一");
        assert_eq!(payload["regionW"], 0.5);
        // body 超 60000 字节拦截。
        let huge = AnnotationCreateBody {
            body: "x".repeat(MAX_ANNOTATION_BODY_BYTES + 1),
            ..body.clone()
        };
        assert!(matches!(huge.validate(), Err(VisionError::Validation(_))));
        assert!(
            AnnotationCreateBody {
                body: "y".repeat(MAX_ANNOTATION_BODY_BYTES),
                ..body.clone()
            }
            .validate()
            .is_ok(),
            "恰好等于上限放行"
        );
        // region 越界拦截（0..1 归一化四字段逐一校验）。
        for bad in [
            AnnotationCreateBody {
                region_x: -0.01,
                ..body.clone()
            },
            AnnotationCreateBody {
                region_y: 1.5,
                ..body.clone()
            },
            AnnotationCreateBody {
                region_w: 2.0,
                ..body.clone()
            },
            AnnotationCreateBody {
                region_h: -1.0,
                ..body.clone()
            },
        ] {
            assert!(matches!(bad.validate(), Err(VisionError::Validation(_))));
        }
    }

    /// 更新请求体**只放 body**（region 不可改——结构上禁传；盘点 annotation PUT 行）。
    #[test]
    fn annotation_update_body_only_body() {
        let body = AnnotationUpdateBody {
            body: "改后正文".into(),
        };
        assert_eq!(
            serde_json::to_value(&body).unwrap(),
            serde_json::json!({"body": "改后正文"})
        );
    }

    /// VIS-12 视图态：90° 步进归一 %360、翻转切换、缩放钳制、平移累加、复位。
    #[test]
    fn transform_rotate_flip_zoom_pan_reset() {
        let mut t = ViewerTransform::identity();
        assert_eq!(t.rotation_deg, 0);
        assert_eq!(t.zoom, 1.0);
        t.rotate_cw();
        t.rotate_cw();
        assert_eq!(t.rotation_deg, 180);
        t.rotate_cw();
        t.rotate_cw();
        assert_eq!(t.rotation_deg, 0, "四次 90° 回零（归一余数）");
        t.rotate_ccw();
        assert_eq!(t.rotation_deg, 270);
        t.toggle_flip_h();
        t.toggle_flip_h();
        assert!(!t.flip_h, "双次切换回原");
        t.toggle_flip_v();
        assert!(t.flip_v);
        // 缩放连乘 + 钳制（超下限/上限截断）。
        t.zoom_by(2.0);
        t.zoom_by(2.0);
        t.zoom_by(2.0);
        assert_eq!(t.zoom, MAX_ZOOM);
        t.zoom_by(0.001);
        assert_eq!(t.zoom, MIN_ZOOM);
        // D21：非有限倍率整体 no-op（NaN 不污染、inf 不越界）。
        t.zoom_by(f32::NAN);
        assert_eq!(
            t.zoom, MIN_ZOOM,
            "NaN 倍率 no-op（clamp 对 NaN 返 NaN 会永久污染）"
        );
        t.zoom_by(f32::INFINITY);
        assert_eq!(t.zoom, MIN_ZOOM, "inf 倍率 no-op");
        t.zoom_by(2.0);
        assert_eq!(t.zoom, 0.5, "no-op 后续连乘恢复正常");
        // 平移累加。
        t.pan_by(0.1, -0.2);
        t.pan_by(0.05, 0.05);
        assert!((t.pan_x - 0.15).abs() < f32::EPSILON);
        assert!((t.pan_y - -0.15).abs() < f32::EPSILON);
        // 复位全清。
        t.reset();
        assert_eq!(t, ViewerTransform::identity());
    }

    /// 本地批注缓存往返：insert（kind/payload）→ local_annotations 行视图解析
    /// → 软删后 list 隐藏；payload 非合法 JSON 容错不炸。
    #[tokio::test]
    async fn local_annotation_cache_roundtrip() {
        let pool = pool().await;
        let payload = serde_json::json!({
            "body": "解说全文", "regionX": 0.1, "regionY": 0.2, "regionW": 0.3, "regionH": 0.4
        })
        .to_string();
        db::annotations::insert_annotation(&pool, "a1", "p1", "text", &payload)
            .await
            .unwrap();
        db::annotations::insert_annotation(
            &pool,
            "a2",
            "p1",
            "text",
            "not-json-is-still-inserted-by-db",
        )
        .await
        .ok();
        let listed = local_annotations(&pool, "p1").await.unwrap();
        assert_eq!(
            listed.len(),
            1,
            "仅合法 payload 行入列（db 层 validate 拒绝第二行）"
        );
        assert_eq!(listed[0].id, "a1");
        assert_eq!(listed[0].body.as_deref(), Some("解说全文"));
        assert!((listed[0].region_x - 0.1).abs() < f64::EPSILON);
        assert!((listed[0].region_h - 0.4).abs() < f64::EPSILON);
        // 软删后本地 list 不含（get 仍可见，回收/审计视角归 db 层）。
        db::annotations::soft_delete_annotation(&pool, "a1")
            .await
            .unwrap();
        assert!(local_annotations(&pool, "p1").await.unwrap().is_empty());
        // 兜底正文解析：合法/非法/空白。
        assert_eq!(body_from_payload(&payload).as_deref(), Some("解说全文"));
        assert_eq!(body_from_payload("{oops"), None);
        assert_eq!(body_from_payload("{}"), None);
        assert_eq!(body_from_payload(r#"{"body":"   "}"#), None, "纯空白无正文");
    }

    /// 信息面板往返：load_info_panel → write_exif_local/set_favorite_local → 重读一致
    /// （T-VIS-04：EXIF 六列 + favorite 服务端不承载，本地 db 承接）。
    #[tokio::test]
    async fn info_panel_exif_favorite_roundtrip() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[photo_row("p1")])
            .await
            .unwrap();
        let panel = load_info_panel(&pool, "p1").await.unwrap().expect("应读到");
        assert_eq!(panel.width, Some(1920));
        assert_eq!(panel.taken_at.as_deref(), Some("2026-11-01T10:00:00.000Z"));
        assert!(!panel.favorite && panel.camera.is_none());
        // 缓存 miss → None。
        assert!(load_info_panel(&pool, "nope").await.unwrap().is_none());
        // EXIF 六列本地写（部分列留 NULL）+ favorite 置顶。
        let exif = db::photos::ExifWrite {
            camera: Some("Sony A7IV".into()),
            lens: Some("FE 24-70".into()),
            iso: Some(800),
            aperture: Some("f/2.8".into()),
            shutter: Some("1/125".into()),
            gps: None,
        };
        assert_eq!(write_exif_local(&pool, "p1", &exif).await.unwrap(), 1);
        assert_eq!(set_favorite_local(&pool, "p1", true).await.unwrap(), 1);
        let again = load_info_panel(&pool, "p1").await.unwrap().unwrap();
        assert_eq!(again.camera.as_deref(), Some("Sony A7IV"));
        assert_eq!(again.iso, Some(800));
        assert_eq!(again.shutter.as_deref(), Some("1/125"));
        assert!(again.gps.is_none(), "缺失列保留 NULL");
        assert!(again.favorite);
        // 不存在 id：两写均 0 行。
        assert_eq!(write_exif_local(&pool, "nope", &exif).await.unwrap(), 0);
        assert_eq!(set_favorite_local(&pool, "nope", true).await.unwrap(), 0);
    }

    /// VIS-16 解说兜底组成：annotations body 全文（空/纯空白跳过）；detail 无
    /// description 字段（T-VIS-05）——不臆造 caption 端点。
    #[tokio::test]
    async fn captions_from_detail_composition() {
        let raw = r#"{"photo":{"id":"p1"},
            "categories":[],
            "annotations":[
                {"id":"a1","photoId":"p1","body":"第一段解说"},
                {"id":"a2","photoId":"p1","body":"   "},
                {"id":"a3","photoId":"p1"},
                {"id":"a4","photoId":"p1","body":"第二段解说"}
            ]}"#;
        let detail: PhotoDetailDto = serde_json::from_str(raw).unwrap();
        assert_eq!(
            captions_from_detail(&detail),
            vec!["第一段解说".to_string(), "第二段解说".to_string()]
        );
        let empty: PhotoDetailDto = serde_json::from_str(r#"{"photo":{"id":"p1"}}"#).unwrap();
        assert!(captions_from_detail(&empty).is_empty());
    }

    /// 本地解说兜底读（断网放映/查看器消费；annotations 升序拼接）。
    #[tokio::test]
    async fn local_captions_joins_bodies_in_order() {
        let pool = pool().await;
        let payload = |b: &str| {
            serde_json::json!({"body": b, "regionX": 0.0, "regionY": 0.0, "regionW": 1.0, "regionH": 1.0})
                .to_string()
        };
        db::annotations::insert_annotation(&pool, "a1", "p1", "text", &payload("解说甲"))
            .await
            .unwrap();
        db::annotations::insert_annotation(&pool, "a2", "p1", "text", &payload("解说乙"))
            .await
            .unwrap();
        db::annotations::insert_annotation(&pool, "a3", "p2", "text", &payload("别张的"))
            .await
            .unwrap();
        assert_eq!(
            local_captions(&pool, "p1").await.unwrap(),
            vec!["解说甲".to_string(), "解说乙".to_string()]
        );
        assert!(local_captions(&pool, "ghost").await.unwrap().is_empty());
    }
}
