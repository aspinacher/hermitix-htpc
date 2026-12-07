// media library DTO (rule-22 split)
#[allow(unused_imports)]
use super::common::{db_err, DEFAULT_PAGE_SIZE};
#[allow(unused_imports)]
use crate::client::MediaError;
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};

/// 媒体条目 DTO（L2 MediaItem 平铺实体）。
///
/// 命名口径：L2 Jackson 默认 camelCase（`objectKey/titleRaw/fileSize…`，无命名
/// 策略配置，源码实证）；契约盘点「snake_case」列与 Map 信封 snake_case 并存
/// （sample 均 pending-live-capture，04 §2.1 双路识别精神），故逐字段 `alias`
/// 同收 snake_case，两种形态均可解析（订正旧仓 camelCase-only 拍平）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItemDto {
    pub id: String,
    /// 刮削后标题（L2 服务端实体无此列；sync push/本地刮削回填时携带才解析）。
    #[serde(default)]
    pub title: Option<String>,
    /// 原始文件名标题（刮削前 fallback 展示）。
    #[serde(default, alias = "title_raw")]
    pub title_raw: Option<String>,
    #[serde(default, alias = "object_key")]
    pub object_key: Option<String>,
    #[serde(default, alias = "category_id")]
    pub category_id: Option<String>,
    #[serde(default, alias = "library_id")]
    pub library_id: Option<String>,
    #[serde(default, alias = "file_size")]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub duration: Option<i64>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub format: Option<String>,
    /// 封面 -> meta.thumbnails(domain='media',variant='t')（本地投影独有列）。
    #[serde(default, alias = "cover_thumb_id")]
    pub cover_thumb_id: Option<String>,
    /// COM-12 分级（1=普通/2=青少年/3=成人；查询层 rating<=r 过滤依据）。
    #[serde(default)]
    pub rating: Option<i64>,
}

impl MediaItemDto {
    /// 投影标题：刮削 title 优先，回落 titleRaw，再回落 id（media_items.title NOT NULL）。
    pub fn display_title(&self) -> String {
        self.title
            .clone()
            .or_else(|| self.title_raw.clone())
            .unwrap_or_else(|| self.id.clone())
    }

    /// DTO → 缓存行。watched/last_position 取既有行（本地反写列，整批投影不清零——
    /// 本地不回滚语义）；deleted 同样保留既有软删态；rating 服务端实体不返回→None。
    pub fn to_row(&self, existing: Option<&db::items::MediaItemRow>) -> db::items::MediaItemRow {
        db::items::MediaItemRow {
            id: self.id.clone(),
            title: self.display_title(),
            title_raw: self.title_raw.clone(),
            object_key: self.object_key.clone(),
            category_id: self.category_id.clone(),
            library_id: self.library_id.clone(),
            file_size: self.file_size,
            duration: self.duration,
            width: self.width,
            height: self.height,
            format: self.format.clone(),
            cover_thumb_id: self.cover_thumb_id.clone(),
            watched: existing.map(|r| r.watched).unwrap_or(false),
            last_position: existing.map(|r| r.last_position).unwrap_or(0),
            // rating：服务端 MediaItem 实体无 rating 列（S1.5 实证，响应恒不返回）——
            // DTO 为 None 时保留既有本地值，防本地分级/刮削回填值被整批投影清掉
            // （不回滚语义同 watched/last_position；真实来源待产品终裁，短期只保不清）。
            rating: self.rating.or_else(|| existing.and_then(|r| r.rating)),
            deleted: existing.map(|r| r.deleted).unwrap_or(false),
        }
    }
}

/// MEDIA-19 分页信封（Map 平铺 snake_case：page/size/total/items）。
/// page/size 缺失时按契约默认 1/50（服务端非数字静默回落，客户端同口径）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaListDto {
    #[serde(default = "default_page")]
    pub page: i64,
    #[serde(default = "default_size")]
    pub size: i64,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub items: Vec<MediaItemDto>,
}

fn default_page() -> i64 {
    1
}

fn default_size() -> i64 {
    DEFAULT_PAGE_SIZE
}

/// 媒体库 DTO（MEDIA-16，MediaLibrary 平铺实体，数组直出无信封）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDto {
    pub id: String,
    pub name: String,
    /// 库类型（服务端字段名 `type`，Rust 关键字改名）。
    #[serde(rename = "type")]
    pub lib_type: Option<String>,
    #[serde(default, alias = "storage_path")]
    pub storage_path: Option<String>,
    #[serde(default, alias = "scan_cron")]
    pub scan_cron: Option<String>,
    #[serde(default, alias = "user_id")]
    pub user_id: Option<String>,
}

/// 分类 DTO（MEDIA-30，Category 平铺实体；item_count=含全部子孙的子树计数）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: String,
    pub name: String,
    #[serde(default, alias = "parent_id")]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort: Option<i64>,
    #[serde(default, alias = "item_count")]
    pub item_count: Option<i64>,
}

/// MEDIA-18 扫描请求体（prefix 可省；None 时序列化为 `{}`）。
#[derive(Debug, Clone, Serialize)]
pub struct ScanBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

/// MEDIA-18 扫描结果（Map snake_case：prefix/scanned/added/refreshed/skipped）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScanResultDto {
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub scanned: i64,
    #[serde(default)]
    pub added: i64,
    #[serde(default)]
    pub refreshed: i64,
    #[serde(default)]
    pub skipped: i64,
}

/// MEDIA-31 新建分类请求体（name 必填；parent_id 可省——None 时序列化不出现，
/// 同 M3-b ScanBody 的 skip 口径）。字段名按契约盘点 body 口径（name/parent_id）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryCreateBody {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
}

impl CategoryCreateBody {
    /// 空 name（含纯空白）客户端先行拦截：MEDIA-31 服务端**无** name 校验
    /// （category.name NOT NULL，空 name 硬插→500），先行拦截省一趟必然失败的往返
    /// （同 update_media/search_metadata 的客户端前置口径）。
    pub fn validate(&self) -> Result<(), MediaError> {
        if self.name.trim().is_empty() {
            return Err(MediaError::Validation(
                "分类 name 必填（MEDIA-31：服务端无校验，NOT NULL→500，防呆拦截）".into(),
            ));
        }
        Ok(())
    }
}

/// MEDIA-32 更新分类请求体：契约只载明 name（**不提供 parent_id 移动**——未载明即不臆造，
/// UI 若需移动分类按缺口上报）。name None=空更新、空串（含纯空白）均被 validate 拦截。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CategoryUpdateBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl CategoryUpdateBody {
    /// name None=空更新 / 空串均先行拦截：MEDIA-32 name 空串→服务端 400。
    pub fn validate(&self) -> Result<(), MediaError> {
        match self.name.as_deref() {
            Some(n) if !n.trim().is_empty() => Ok(()),
            _ => Err(MediaError::Validation(
                "分类 name 必填非空（MEDIA-32：空串→400）".into(),
            )),
        }
    }
}

/// 列表过滤参数（MEDIA-19 服务端 query：library_id/category_id；空串按服务端口径忽略）。
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaListFilter<'a> {
    pub category_id: Option<&'a str>,
    pub library_id: Option<&'a str>,
}

impl<'a> MediaListFilter<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn category(mut self, id: &'a str) -> Self {
        self.category_id = Some(id);
        self
    }

    pub fn library(mut self, id: &'a str) -> Self {
        self.library_id = Some(id);
        self
    }

    /// page/size 之外的 query 参数对（键值均 String，供 &[(&str,&str)] 形参转换）。
    pub fn pairs(&self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        if let Some(c) = self.category_id.filter(|s| !s.is_empty()) {
            v.push(("category_id".to_string(), c.to_string()));
        }
        if let Some(l) = self.library_id.filter(|s| !s.is_empty()) {
            v.push(("library_id".to_string(), l.to_string()));
        }
        v
    }
}
