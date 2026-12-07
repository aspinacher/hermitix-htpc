// vision viewer types (rule-22 split)
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use crate::timeline::PhotoDto;
#[allow(unused_imports)]
use hermitix_net::download::{DownloadEngine, DownloadId, DownloadPriority, DownloadTask};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use std::sync::Arc;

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
