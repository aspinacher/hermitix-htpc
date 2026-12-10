//! detail（M3-b 读侧+写侧）：媒体详情 / 局部更新 / 删除 / 手动书签 / 元数据刮削。
//!
//! 契约锚点（04 §4.1 media 组 + 契约盘点实测口径，与 04 旧稿冲突以盘点为准）：
//! - MEDIA-23 `GET /api/media/{id}`：404「媒体不存在」；
//! - MEDIA-24 `PUT /api/media/{id}`：**局部更新只认 title/category_id 两字段**，
//!   返回**状态对象而非实体**（订正 04 旧稿「实体」表述）；
//! - MEDIA-25 `DELETE /api/media/{id}`：归属者或 admin 才可删否则 403；
//!   `?purge_object=true` 才删真实对象与转码产物；本地 soft-delete 流程=
//!   get_item 读原行 → deleted=true → refresh_items 回写；
//! - MED-25 降级链（04 §1.5 gap）：服务端无 chapters/intro 端点 → 手动书签本地优先
//!   （db::marks，auto_detected=0）+ sync_outbox 入队待 M3-c 同步器推送；
//! - MEDIA-28 `GET /api/media/{id}/metadata`：found=false 时 metadata=null；
//! - MEDIA-29 `POST .../metadata/refresh`：body 可带 q 覆盖刮削关键词，缺省 titleRaw；
//!   TMDB 未配置→configured=false；MEDIA-40 `GET /api/metadata/search`：q 必填空则 400。
//!
//! 本地口径（14:26 裁决）：服务端先写成功 → 本地缓存同调用刷新（不回滚语义）；
//! 本地原创数据（marks）走 outbox（§5.1 写前日志，同库同事务红线 P1）。

use hermitix_net::Queue;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::client::{MediaClient, MediaError};
use crate::db;
use crate::library::{db_err, MediaItemDto};

/// MEDIA-24 PUT 请求体：局部更新只认 title/category_id 两字段（None 字段不出现在 body）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaItemUpdateBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
}

impl MediaItemUpdateBody {
    /// 两字段全 None = 空更新：服务端按「保留原值」处理，客户端先行拦截省一次空转请求。
    pub fn validate(&self) -> Result<(), MediaError> {
        if self.title.is_none() && self.category_id.is_none() {
            return Err(MediaError::Validation(
                "title/category_id 至少给一个（MEDIA-24 只认这两字段）".into(),
            ));
        }
        Ok(())
    }
}

/// MEDIA-24 PUT 响应：**状态对象**（status=updated/media_id）而非实体。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaStatusDto {
    pub status: String,
    pub media_id: String,
}

/// MEDIA-25 DELETE 响应：status=deleted/media_id/purged（purged=?purge_object 回执）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaDeleteResultDto {
    pub status: String,
    pub media_id: String,
    #[serde(default)]
    pub purged: bool,
}

/// Q-P17b：版本列表回包（`GET /api/media/{id}/versions`）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaVersionsDto {
    pub media_id: String,
    pub versions: Vec<MediaVersionDto>,
}

/// Q-P17b：单个版本行（原型 media.detail「版本」Tab：标题 + 体积/分辨率/编码 + 是否当前）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaVersionDto {
    pub item_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub codec_video: Option<String>,
    #[serde(default)]
    pub codec_audio: Option<String>,
    #[serde(default)]
    pub duration: Option<i64>,
    #[serde(default)]
    pub is_current: bool,
}

/// Q-P17b：同影片的**版本列表**（服务端按 tmdb_id 分组；无 tmdb_id → 空列表）。
pub async fn list_versions(client: &MediaClient, id: &str) -> Result<MediaVersionsDto, MediaError> {
    client
        .get(&format!("/api/media/{id}/versions"), Queue::Interactive)
        .await
}

/// Q-P17c：章节回包（`GET /api/media/{id}/chapters`；服务端 ffprobe **实时探测**）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaChaptersDto {
    pub media_id: String,
    #[serde(default)]
    pub chapters: Vec<MediaChapterDto>,
    /// 容器时长（秒；探测缺失 → None，**禁把 null 当 0**）。
    #[serde(default)]
    pub duration: Option<i64>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub codec_video: Option<String>,
    #[serde(default)]
    pub codec_audio: Option<String>,
}

/// Q-P17c：单章节（原型 media.detail「章节」Tab：`章节 N · 标题` + `00:00 - 00:18`）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MediaChapterDto {
    pub index: i64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub start_seconds: Option<f64>,
    #[serde(default)]
    pub end_seconds: Option<f64>,
}

/// Q-P17c：章节列表（服务端 ffprobe 探测；**探测失败 → 显式错误**，禁假空列表）。
pub async fn list_chapters(client: &MediaClient, id: &str) -> Result<MediaChaptersDto, MediaError> {
    client
        .get(&format!("/api/media/{id}/chapters"), Queue::Interactive)
        .await
}

/// MEDIA-23：媒体详情（404「媒体不存在」→ MediaError::NotFound 由 client 层映射）。
pub async fn get_media(client: &MediaClient, id: &str) -> Result<MediaItemDto, MediaError> {
    client
        .get(&format!("/api/media/{id}"), Queue::Interactive)
        .await
}

/// MEDIA-24：局部更新（title/category_id；空更新客户端先行拦截）。
pub async fn update_media(
    client: &MediaClient,
    id: &str,
    title: Option<&str>,
    category_id: Option<&str>,
) -> Result<MediaStatusDto, MediaError> {
    let body = MediaItemUpdateBody {
        title: title.map(str::to_string),
        category_id: category_id.map(str::to_string),
    };
    body.validate()?;
    client
        .put_json(&format!("/api/media/{id}"), &body, Queue::Interactive)
        .await
}

/// 本地 soft-delete：读原行 → deleted=true → refresh_items 回写（同库同事务 P1）。
/// 不存在返 Ok(None)（幂等：重复删除不报错）。
pub async fn soft_delete_local(
    pool: &SqlitePool,
    id: &str,
) -> Result<Option<db::items::MediaItemRow>, MediaError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    let existing = db::items::get_item(&mut *tx, id).await.map_err(db_err)?;
    let Some(mut row) = existing else {
        tx.rollback().await.map_err(db_err)?;
        return Ok(None);
    };
    row.deleted = true;
    db::items::refresh_items(&mut *tx, &[row.clone()])
        .await
        .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Some(row))
}

/// MEDIA-25：服务端删除 + 本地缓存同步软删（服务端先写成功 → 本地刷新，不回滚语义）。
/// purge_object=true 才删真实对象与转码产物；query 内嵌 path（client DELETE 无 params 形参，
/// ApiClient::build_url 对 join 后 path 的 query 段原样保留，无尾 `?` 副作用）。
pub async fn delete_media(
    client: &MediaClient,
    pool: &SqlitePool,
    id: &str,
    purge_object: bool,
) -> Result<MediaDeleteResultDto, MediaError> {
    let path = if purge_object {
        format!("/api/media/{id}?purge_object=true")
    } else {
        format!("/api/media/{id}")
    };
    let ack: Option<MediaDeleteResultDto> = client.delete_req(&path, Queue::Interactive).await?;
    let ack = ack.ok_or_else(|| {
        MediaError::Internal(
            "DELETE /api/media/{id} 应回 200+状态对象（盘点 MEDIA-25；204 为 categories 口径）"
                .into(),
        )
    })?;
    soft_delete_local(pool, id).await?;
    Ok(ack)
}

/// MED-25 降级链：写本地手册签（db::marks，auto_detected=0）+ sync_outbox 入队，
/// 同库同事务（§5.1 红线）。payload=JSON 快照；entity_type="media_mark"（服务端无
/// media_mark 端点，按 04 §1.5 gap 口径登记，M3-c 同步器兑现推送）；client_seq 由
/// 调用方（同步编排器）维护本设备单调序号。
pub async fn set_mark_local(
    pool: &SqlitePool,
    media_id: &str,
    intro_secs: Option<i64>,
    outro_secs: Option<i64>,
    client_seq: i64,
) -> Result<(), MediaError> {
    let payload = serde_json::json!({
        "media_id": media_id,
        "intro_secs": intro_secs,
        "outro_secs": outro_secs,
        "auto_detected": false,
    })
    .to_string();
    let mut tx = pool.begin().await.map_err(db_err)?;
    db::marks::set_mark(&mut *tx, media_id, intro_secs, outro_secs, false)
        .await
        .map_err(db_err)?;
    db::outbox::enqueue(
        &mut *tx,
        "media_mark",
        media_id,
        "upsert",
        Some(&payload),
        client_seq,
        None,
    )
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// 清本地手册签：marks 行删 + outbox 墓碑（entity_type="media_mark", op="delete",
/// payload 空——墓碑只需 id）。
pub async fn clear_mark_local(
    pool: &SqlitePool,
    media_id: &str,
    client_seq: i64,
) -> Result<(), MediaError> {
    let mut tx = pool.begin().await.map_err(db_err)?;
    db::marks::clear_mark(&mut *tx, media_id)
        .await
        .map_err(db_err)?;
    db::outbox::enqueue(
        &mut *tx,
        "media_mark",
        media_id,
        "delete",
        None,
        client_seq,
        None,
    )
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(())
}

/// 读本地书签（播放器跳过点消费；不存在返回 None）。
pub async fn get_mark_local(
    pool: &SqlitePool,
    media_id: &str,
) -> Result<Option<db::marks::MediaMark>, MediaError> {
    db::marks::get_mark(pool, media_id).await.map_err(db_err)
}

/// ㊲轮（Q-P17d）：**位置型书签**本地 API（**纯本地**——服务端无对应端点/专表）。
///
/// 口径：与 `media_marks`（**片头片尾跳过点**）**不是同一实体** → 两表并存，禁混用。
/// **不入 sync_outbox**（服务端未注册书签实体桶；入队会被同步器判「unknown entity」拒绝
/// → 禁造伪同步意图）；纯本地单表写，同库同事务红线不适用。
/// 新增位置型书签（返回自增 id；标题 None=未命名）。
pub async fn add_bookmark_local(
    pool: &SqlitePool,
    media_id: &str,
    position_secs: i64,
    title: Option<&str>,
) -> Result<i64, MediaError> {
    db::bookmarks::add_bookmark(pool, media_id, position_secs, title)
        .await
        .map_err(db_err)
}

/// 读某媒体的全部位置型书签（按位置升序）。
pub async fn list_bookmarks_local(
    pool: &SqlitePool,
    media_id: &str,
) -> Result<Vec<db::bookmarks::BookmarkRow>, MediaError> {
    db::bookmarks::list_bookmarks(pool, media_id)
        .await
        .map_err(db_err)
}

/// 删位置型书签（按 id；0 行=不存在，幂等）。
pub async fn delete_bookmark_local(pool: &SqlitePool, id: i64) -> Result<u64, MediaError> {
    db::bookmarks::delete_bookmark(pool, id)
        .await
        .map_err(db_err)
}

/// 元数据 DTO（L2 MediaMetadata 平铺实体；命名同 MediaItemDto 双收口径）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaMetadataDto {
    #[serde(default, alias = "item_id")]
    pub item_id: Option<String>,
    #[serde(default, alias = "tmdb_id")]
    pub tmdb_id: Option<i64>,
    #[serde(default, alias = "douban_id")]
    pub douban_id: Option<String>,
    #[serde(default, alias = "title_cn")]
    pub title_cn: Option<String>,
    #[serde(default, alias = "title_en")]
    pub title_en: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default, alias = "poster_url")]
    pub poster_url: Option<String>,
    #[serde(default, alias = "backdrop_url")]
    pub backdrop_url: Option<String>,
    #[serde(default, alias = "release_date")]
    pub release_date: Option<String>,
    #[serde(default)]
    pub rating: Option<f64>,
    #[serde(default)]
    pub genres: Option<String>,
    #[serde(default, alias = "cast_names")]
    pub cast_names: Option<String>,
    #[serde(default)]
    pub director: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub runtime: Option<i64>,
}

/// MEDIA-28：GET /metadata 包装（found=false 时 metadata=null）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MetadataEnvelopeDto {
    #[serde(default)]
    pub found: bool,
    #[serde(default)]
    pub metadata: Option<MediaMetadataDto>,
}

/// MEDIA-29：refresh 请求体（q 可省；缺省服务端取 titleRaw）。
#[derive(Debug, Clone, Default, Serialize)]
pub struct MetadataRefreshBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
}

/// MEDIA-29：refresh 响应（media_id/configured/found/metadata；TMDB 未配置→configured=false）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MetadataRefreshDto {
    pub media_id: String,
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub found: bool,
    #[serde(default)]
    pub metadata: Option<MediaMetadataDto>,
}

/// MEDIA-40：metadata/search 包装（configured/found/result；q 必填空则 400）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MetadataSearchDto {
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub found: bool,
    #[serde(default)]
    pub result: Option<MediaMetadataDto>,
}

/// MEDIA-28：读媒体元数据（found=false → None；调用方空态展示「暂无元数据」）。
pub async fn get_metadata(
    client: &MediaClient,
    id: &str,
) -> Result<Option<MediaMetadataDto>, MediaError> {
    let env: MetadataEnvelopeDto = client
        .get(&format!("/api/media/{id}/metadata"), Queue::Interactive)
        .await?;
    Ok(if env.found { env.metadata } else { None })
}

/// MEDIA-29：触发刮削刷新（q 可覆盖关键词；刮削属慢外部依赖，走 Background 队列）。
pub async fn refresh_metadata(
    client: &MediaClient,
    id: &str,
    q: Option<&str>,
) -> Result<MetadataRefreshDto, MediaError> {
    let body = MetadataRefreshBody {
        q: q.map(str::to_string),
    };
    client
        .post_json(
            &format!("/api/media/{id}/metadata/refresh"),
            &body,
            Queue::Background,
        )
        .await
}

/// MEDIA-40：元数据搜索（q 必填；客户端空值先行拦截，省一次必 400 的往返）。
pub async fn search_metadata(
    client: &MediaClient,
    q: &str,
) -> Result<MetadataSearchDto, MediaError> {
    if q.trim().is_empty() {
        return Err(MediaError::Validation(
            "q 必填（MEDIA-40：空则 400）".into(),
        ));
    }
    let refs: Vec<(&str, &str)> = vec![("q", q)];
    client
        .get_query("/api/metadata/search", &refs, Queue::Interactive)
        .await
}

#[path = "detail/tests_contract.rs"]
#[cfg(test)]
mod tests_contract;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    /// metadata DTO 两态：found=true 带实体；found=false 时 metadata=null→None。
    #[tokio::test]
    async fn metadata_envelope_two_states() {
        let found: MetadataEnvelopeDto = serde_json::from_str(
            r#"{"found":true,"metadata":{"itemId":"m1","tmdbId":550,"titleCn":"搏击俱乐部",
            "posterUrl":"https://img/p.jpg","rating":8.8,"runtime":139}}"#,
        )
        .unwrap();
        assert!(found.found);
        let meta = found.metadata.expect("found=true 应带实体");
        assert_eq!(meta.tmdb_id, Some(550));
        assert_eq!(meta.title_cn.as_deref(), Some("搏击俱乐部"));
        assert_eq!(meta.rating, Some(8.8));
        assert_eq!(meta.runtime, Some(139));
        let missing: MetadataEnvelopeDto =
            serde_json::from_str(r#"{"found":false,"metadata":null}"#).unwrap();
        assert!(!missing.found);
        assert!(missing.metadata.is_none(), "found=false 时 metadata=null");
        // snake_case 实体同样双收。
        let snake: MetadataEnvelopeDto = serde_json::from_str(
            r#"{"found":true,"metadata":{"item_id":"m2","title_cn":"千与千寻","release_date":"2001-07-20"}}"#,
        )
        .unwrap();
        assert_eq!(snake.metadata.unwrap().item_id.as_deref(), Some("m2"));
    }

    /// refresh/search 包装 serde（configured 两态 + result null）。
    #[tokio::test]
    async fn refresh_and_search_dtos_serde() {
        let r: MetadataRefreshDto = serde_json::from_str(
            r#"{"media_id":"m1","configured":false,"found":false,"metadata":null}"#,
        )
        .unwrap();
        assert_eq!(r.media_id, "m1");
        assert!(!r.configured, "TMDB 未配置→configured=false");
        assert!(!r.found);
        assert!(r.metadata.is_none());
        let s: MetadataSearchDto = serde_json::from_str(
            r#"{"configured":true,"found":true,"result":{"itemId":"x","titleEn":"Fight Club"}}"#,
        )
        .unwrap();
        assert!(s.configured && s.found);
        assert_eq!(s.result.unwrap().title_en.as_deref(), Some("Fight Club"));
    }

    /// 状态对象 DTO（PUT/DELETE 回执，snake_case 平铺）。
    #[tokio::test]
    async fn status_and_delete_ack_serde() {
        let st: MediaStatusDto =
            serde_json::from_str(r#"{"status":"updated","media_id":"m1"}"#).unwrap();
        assert_eq!(st.status, "updated");
        assert_eq!(st.media_id, "m1");
        let del: MediaDeleteResultDto =
            serde_json::from_str(r#"{"status":"deleted","media_id":"m1","purged":true}"#).unwrap();
        assert_eq!(del.status, "deleted");
        assert!(del.purged);
        let del2: MediaDeleteResultDto =
            serde_json::from_str(r#"{"status":"deleted","media_id":"m1"}"#).unwrap();
        assert!(!del2.purged);
    }

    /// PUT body serde：只序列化 Some 字段；空更新 validate 拦截。
    #[tokio::test]
    async fn update_body_serde_and_validate() {
        let body = MediaItemUpdateBody {
            title: Some("新题".into()),
            category_id: None,
        };
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"title": "新题"}),
            "None 字段不出现在 body"
        );
        assert!(body.validate().is_ok());
        let empty = MediaItemUpdateBody::default();
        assert!(matches!(empty.validate(), Err(MediaError::Validation(_))));
        // category_id 单字段同样放行。
        let cat_only = MediaItemUpdateBody {
            title: None,
            category_id: Some("c1".into()),
        };
        assert!(cat_only.validate().is_ok());
        assert_eq!(
            serde_json::to_value(&cat_only).unwrap(),
            serde_json::json!({"category_id": "c1"})
        );
    }

    /// soft-delete 读改回写往返：deleted=true 落库可读回；不存在返 None。
    #[tokio::test]
    async fn soft_delete_read_modify_write_roundtrip() {
        let pool = pool().await;
        let dto = crate::library::MediaItemDto {
            id: "m1".into(),
            title: Some("Alpha".into()),
            title_raw: Some("Alpha.mkv".into()),
            object_key: Some("media/m1.mkv".into()),
            category_id: Some("c1".into()),
            library_id: Some("lib-1".into()),
            file_size: Some(2048),
            duration: Some(900),
            width: Some(1920),
            height: Some(1080),
            format: Some("mkv".into()),
            cover_thumb_id: Some("t1".into()),
            rating: Some(1),
        };
        crate::library::cache_items(&pool, &[dto]).await.unwrap();
        let updated = soft_delete_local(&pool, "m1")
            .await
            .unwrap()
            .expect("应软删");
        assert!(updated.deleted);
        let read = db::items::get_item(&pool, "m1").await.unwrap().unwrap();
        assert!(read.deleted, "deleted=true 应已回写缓存");
        // 其它列不被读改流程动（title/进度保持）。
        assert_eq!(read.title, "Alpha");
        // 幂等：不存在 id 返 None 不报错。
        assert!(soft_delete_local(&pool, "nope").await.unwrap().is_none());
    }

    /// marks outbox 入队：set → marks 行 + sync_outbox 行（entity_type/op/payload/client_seq）。
    #[tokio::test]
    async fn set_mark_writes_local_and_outbox() {
        let pool = pool().await;
        set_mark_local(&pool, "m1", Some(30), None, 7)
            .await
            .unwrap();
        let mark = get_mark_local(&pool, "m1")
            .await
            .unwrap()
            .expect("书签应落库");
        assert_eq!(mark.intro_secs, Some(30));
        assert_eq!(mark.outro_secs, None);
        assert!(!mark.auto_detected, "手动书签 auto_detected=0");
        let (entity_type, entity_id, op, payload, client_seq): (
            String,
            String,
            String,
            String,
            i64,
        ) = sqlx::query_as(
            "SELECT entity_type, entity_id, op, payload, client_seq FROM sync_outbox \
                 WHERE entity_type = 'media_mark' AND entity_id = 'm1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(entity_type, "media_mark");
        assert_eq!(entity_id, "m1");
        assert_eq!(op, "upsert");
        assert_eq!(client_seq, 7);
        let snap: serde_json::Value = serde_json::from_str(&payload).expect("payload 应为 JSON");
        assert_eq!(snap["media_id"], "m1");
        assert_eq!(snap["intro_secs"], 30);
        assert_eq!(snap["auto_detected"], false);
    }

    /// clear 走 outbox 墓碑（op=delete、payload 空），marks 行删。
    #[tokio::test]
    async fn clear_mark_enqueues_tombstone() {
        let pool = pool().await;
        set_mark_local(&pool, "m1", Some(30), Some(180), 1)
            .await
            .unwrap();
        clear_mark_local(&pool, "m1", 8).await.unwrap();
        assert!(get_mark_local(&pool, "m1").await.unwrap().is_none());
        let (op, payload): (String, Option<String>) = sqlx::query_as(
            "SELECT op, payload FROM sync_outbox WHERE op = 'delete' AND entity_id = 'm1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(op, "delete");
        assert!(payload.is_none(), "墓碑 payload 为空（只需 id）");
    }
}
