//! trash（M4-c，vision-albums-worker 施工）：回收站=30 天软删/单张+批量还原/到期通知。
//! 页面 vision.trash｜功能点 VIS-35｜D-VIS-01 已裁：服务端照片删除=硬删无回收站
//! （deleteObject+deleteRow 级联，V1~V6 无 deleted_at）→客户端本地镜像兜底：
//! 删除走 db photos 软删三列（deleted/deleted_at/purge_after=deleted_at+30d §7.2）+purge_expired
//! 到期清理；还原仅本地元数据级（服务端已销毁的原图不可还原=如实降级提示，禁虚假承诺）。
//! 到期通知阈值与「即将过期」清单经 list_timeline/deleted 过滤本地计算。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/图片领域/契约盘点.md §3 差异明细 D-VIS-01）：
//! - 服务端事实：`DELETE /api/vision/photo/{id}` 回 `{deleted:true}`——**硬删**：
//!   deleteObject 删原图+缩略图对象，deleteRow 级联批注/分类链接/标签链接/相册链接
//!   （`VisionEndpoints.java:1079-1104` 实证）；V1~V6 十表无 deleted_at/软删/回收站字段
//!   → 30 天恢复在服务端侧不可实现（VIS-35「误删进回收站、30 天内 100% 可恢复」G5 受损）。
//! - 处置（D-VIS-01 裁）：客户端本地软删镜像，**仅元数据级**——服务端已销毁的原图不可还原，
//!   本模块所有还原路径恒带 `is_metadata_only_restore` 降级标记（调用方据此如实提示，
//!   **禁虚假承诺**「100% 可恢复」）。服务端补 soft delete+回收站三端点（P0）前不构成完整兜底。
//! - 删除流程：**先**服务端 `delete_req::<DeletedFlagDto>("/api/vision/photo/{id}",
//!   Queue::Background)`（回 `{deleted:true}` 有体回包=Ok(Some)；204/无体=HTTP 2xx=删除已被
//!   接受，同样按已销毁收敛），**服务端确认销毁后**才做本地镜像
//!   `db::photos::soft_delete(id, purge_after_from_now(now))`（purge_after=deleted_at+30d §7.2）。
//! - 还原流程：服务端无恢复端点 → `db::photos::restore(id)` 仅本地元数据级还原；
//!   降级文案见 `METADATA_ONLY_RESTORE_NOTICE`。
//! - 到期清理：`db::photos::purge_expired(before)`（before=now，硬删本地镜像行）。
//! - 到期通知：阈值常量 `DEFAULT_EXPIRY_NOTICE_DAYS`（剩余天数≤N 进「即将过期」清单），
//!   经 list_deleted + purge_after 本地计算（T-VIS-08：purge_after 由客户端生成带 Z 无歧义）。
//! - 批量还原/批量删除逐条编排+汇总（复用 albums 模块 `PhotoSelection`+`run_batch`：
//!   串行、失败续跑；批量到期清理=单语句 purge_expired 一次覆盖——db 冻结构无逐条硬删原语，
//!   如实注明）。

use chrono::Utc;
use hermitix_net::Queue;
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::albums::{self, run_batch, PhotoSelection};
use crate::client::{VisionClient, VisionError};
use crate::db;

/// sqlx 错误 → VisionError（DB 层失败归一 Internal，透传原文供排障；同 media library.rs 范本）。
pub fn db_err(e: sqlx::Error) -> VisionError {
    VisionError::Internal(e.to_string())
}

/// VIS-35 保留期（§7.2）：purge_after=deleted_at+30 天（db photos `purge_after_from_now`
/// 已内嵌该口径，本常量供 UI 展示与通知阈值推算）。
pub const RETENTION_DAYS: i64 = 30;

/// 到期通知阈值：「即将过期」=剩余天数 ≤ 本常量（§7.2 + UI 通知口径，模块常量可调）。
pub const DEFAULT_EXPIRY_NOTICE_DAYS: i64 = 7;

/// 还原降级文案（D-VIS-01：服务端原图已销毁，本地还原仅元数据级——调用方 UI 原样展示，
/// 禁改写为「100% 可恢复」式虚假承诺）。
pub const METADATA_ONLY_RESTORE_NOTICE: &str =
    "服务端原图已随删除销毁，本地还原仅恢复列表元数据；如需原图请重新上传";

/// `DELETE /api/vision/photo/{id}` 回包 `{deleted:true}`（D-VIS-01：服务端确认销毁）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DeletedFlagDto {
    #[serde(default)]
    pub deleted: bool,
}

/// 回收站条目（本地镜像行 + 到期推算；purge_after/deleted_at 由本地生成，T-VIS-08 无歧义）。
#[derive(Debug, Clone, PartialEq)]
pub struct TrashEntry {
    pub photo: db::photos::PhotoRow,
    /// 距到期剩余天数（None=purge_after 缺失或不可解析；已过期为负值）。
    pub days_remaining: Option<i64>,
    /// 剩余天数 ≤ `DEFAULT_EXPIRY_NOTICE_DAYS`（含已过期仍驻留）→ 进「即将过期」清单。
    pub expiring_soon: bool,
}

/// 删除流程结果（D-VIS-01：server_confirmed=true 即服务端已物理销毁，禁再承诺可还原）。
#[derive(Debug, Clone, PartialEq)]
pub struct DeletePhotoOutcome {
    pub photo_id: String,
    /// 服务端是否确认销毁（200 {deleted:true} 或 204 无体 2xx 均=已销毁）。
    pub server_confirmed: bool,
    /// 本地镜像是否落成（false=本地本无该照片行——服务端为真相，下次整批投影收敛）。
    pub mirrored: bool,
}

/// 还原结果：**恒带** `is_metadata_only_restore=true` 降级标记（D-VIS-01 客户端本地镜像
/// 仅元数据级，服务端原图不可还原；调用方 UI 据此展示 `METADATA_ONLY_RESTORE_NOTICE`）。
#[derive(Debug, Clone, PartialEq)]
pub struct RestoreOutcome {
    pub photo_id: String,
    /// 本地镜像行是否（幂等）还原成功。
    pub restored: bool,
    /// D-VIS-01 降级标记：恒 true——服务端原图已销毁，本次还原仅本地元数据级。
    pub is_metadata_only_restore: bool,
}

/// 到期剩余天数推算（purge_after - now，按日截断；None=缺失/不可解析）。
/// purge_after 由客户端 `purge_after_from_now` 生成（ISO-8601 UTC 毫秒带 Z），本地无时区歧义。
pub fn days_until_purge(purge_after: Option<&str>, now: chrono::DateTime<Utc>) -> Option<i64> {
    let s = purge_after?;
    let purge = chrono::DateTime::parse_from_rfc3339(s)
        .ok()?
        .with_timezone(&Utc);
    Some((purge - now).num_days())
}

/// now → db/契约同族 ISO-8601 UTC 毫秒串（TXT_NOW/%.3fZ 口径）。
pub fn now_iso(now: chrono::DateTime<Utc>) -> String {
    now.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// PhotoRow → 回收站条目（到期天数 + 即将过期分类；`expiring_soon` 含已过期仍驻留行）。
pub fn trash_entry_from_row(row: db::photos::PhotoRow, now: chrono::DateTime<Utc>) -> TrashEntry {
    let days_remaining = days_until_purge(row.purge_after.as_deref(), now);
    let expiring_soon = matches!(days_remaining, Some(d) if d <= DEFAULT_EXPIRY_NOTICE_DAYS);
    TrashEntry {
        photo: row,
        days_remaining,
        expiring_soon,
    }
}

/// 本地镜像步（服务端确认销毁后调用）：软删三列写入（deleted=1 + deleted_at=now +
/// purge_after=deleted_at+30d §7.2）。返 false=本地本无该照片行（服务端为真相）。
async fn mirror_deleted_locally(
    pool: &SqlitePool,
    photo_id: &str,
    now: chrono::DateTime<Utc>,
) -> Result<bool, VisionError> {
    let purge_after = db::photos::purge_after_from_now(now);
    let affected = db::photos::soft_delete(pool, photo_id, &purge_after)
        .await
        .map_err(db_err)?;
    Ok(affected > 0)
}

/// 删照片（D-VIS-01 完整流程）：**先**服务端硬删（Background 队列，回 `{deleted:true}`；
/// 204 无体 2xx 同样按已销毁收敛）→ **后**本地软删镜像（purge_after=now+30d §7.2）。
/// 顺序纪律：服务端未成功前禁本地软删（防「服务端还在、本地先藏」的视图分裂）。
pub async fn delete_photo(
    client: &VisionClient,
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<DeletePhotoOutcome, VisionError> {
    let confirmed: Option<DeletedFlagDto> = client
        .delete_req(&format!("/api/vision/photo/{photo_id}"), Queue::Background)
        .await?;
    let server_confirmed = match confirmed {
        Some(dto) if dto.deleted => true,
        Some(_) => {
            return Err(VisionError::Validation(
                "服务端未确认删除（photo DELETE 回 {deleted:false}，D-VIS-01 硬删口径异常）".into(),
            ))
        }
        // Ok(None)=204 空 2xx：net delete_req 仅对 2xx 返 Ok → 删除已被服务端接受，
        // 按已销毁收敛（盘点表该行为有体回包；无体=契约漂移但仍成功态，如实降级处理）。
        None => true,
    };
    let now = Utc::now();
    let mirrored = mirror_deleted_locally(pool, photo_id, now).await?;
    Ok(DeletePhotoOutcome {
        photo_id: photo_id.to_string(),
        server_confirmed,
        mirrored,
    })
}

/// VIS-23 批量删照片（服务端无批量端点，禁臆造）：逐条 `delete_photo`（串行、失败续跑、
/// 汇总）。每条内部仍是「服务端硬删→本地镜像」完整流程。
pub async fn batch_delete_photos(
    client: &VisionClient,
    pool: &SqlitePool,
    selection: &PhotoSelection,
) -> Result<albums::BatchSummary, VisionError> {
    run_batch(selection, |photo_id: String| async move {
        delete_photo(client, pool, &photo_id).await.map(|_| ())
    })
    .await
}

/// 还原照片（D-VIS-01：服务端无恢复端点=无网络调用）：`db::photos::restore(id)`
/// 仅本地元数据级还原；**恒返回** `is_metadata_only_restore=true` 降级标记——
/// 调用方 UI 必须展示 `METADATA_ONLY_RESTORE_NOTICE`（原图已销毁，禁虚假承诺）。
/// 本地无该镜像行 → NotFound（无处可还原）。
pub async fn restore_photo(
    pool: &SqlitePool,
    photo_id: &str,
) -> Result<RestoreOutcome, VisionError> {
    let existed = db::photos::get_photo(pool, photo_id)
        .await
        .map_err(db_err)?
        .is_some();
    if !existed {
        return Err(VisionError::NotFound(format!(
            "本地无照片 {photo_id} 的回收站镜像行（无处可还原）"
        )));
    }
    db::photos::restore(pool, photo_id).await.map_err(db_err)?;
    Ok(RestoreOutcome {
        photo_id: photo_id.to_string(),
        restored: true, // 0 行=本已还原（幂等成功态）
        is_metadata_only_restore: true,
    })
}

/// VIS-23 批量还原（同理逐条编排+汇总；失败续跑）。
/// 注意：汇总**不携带**单条降级标记——`is_metadata_only_restore` 对本模块恒 true
/// （D-VIS-01 服务端无恢复端点），调用方对整批统一展示 `METADATA_ONLY_RESTORE_NOTICE`。
pub async fn batch_restore(
    pool: &SqlitePool,
    selection: &PhotoSelection,
) -> Result<albums::BatchSummary, VisionError> {
    run_batch(selection, |photo_id: String| async move {
        restore_photo(pool, &photo_id).await.map(|_| ())
    })
    .await
}

/// 到期清理（before=now）：硬删本地已到期镜像行（命中 idx_photos_purge；未到期/已还原不动）。
/// 批量清理口径说明：db 冻结构无逐条硬删原语 → 单语句 purge_expired 一次覆盖全部到期行
/// （语义等价批量，返回删除行数）。
pub async fn purge_expired_now(
    pool: &SqlitePool,
    now: chrono::DateTime<Utc>,
) -> Result<u64, VisionError> {
    let before = now_iso(now);
    db::photos::purge_expired(pool, &before)
        .await
        .map_err(db_err)
}

/// 回收站清单（deleted=1，deleted_at 倒序=后删在前；limit/offset 分页）。
/// `now` 由调用方注入（测试确定性）；生产入口 `list_trash` 用 Utc::now()。
pub async fn list_trash_at(
    pool: &SqlitePool,
    now: chrono::DateTime<Utc>,
    limit: i64,
    offset: i64,
) -> Result<Vec<TrashEntry>, VisionError> {
    let rows = db::photos::list_deleted(pool, limit, offset)
        .await
        .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .map(|row| trash_entry_from_row(row, now))
        .collect())
}

/// 回收站清单（now=Utc::now()；D-VIS-01 客户端本地镜像读口）。
pub async fn list_trash(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<Vec<TrashEntry>, VisionError> {
    list_trash_at(pool, Utc::now(), limit, offset).await
}

/// 「即将过期」清单（剩余天数 ≤ `DEFAULT_EXPIRY_NOTICE_DAYS`；含已过期仍驻留行——
/// 距 purge 还有窗口或已过窗未清，均对用户有通知价值）。
/// D25：`limit` 语义订正为**结果截断**而非扫描截断——原实现把 limit 直接传给
/// list_deleted，过滤前的扫描截断使窗口外的将过期行被静默漏出（调用方拿到
/// 「不足 limit 条」的清单=静默错结果族，同 tombstone「Ok 不生效」缺陷族）：
/// 回收站行数受 30 天保留期窗口约束有界，先全量列（i64::MAX→SQLite 整表）
/// 再过滤后 take(limit)。
pub async fn expiring_soon(
    pool: &SqlitePool,
    now: chrono::DateTime<Utc>,
    limit: i64,
) -> Result<Vec<TrashEntry>, VisionError> {
    let all = list_trash_at(pool, now, i64::MAX, 0).await?;
    Ok(all
        .into_iter()
        .filter(|e| e.expiring_soon)
        .take(if limit > 0 { limit as usize } else { 0 })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use chrono::TimeZone;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn sample(id: &str) -> db::photos::PhotoRow {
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
            album_id: None,
            description: None,
            deleted: false,
            deleted_at: None,
            purge_after: None,
        }
    }

    fn fixed_now() -> chrono::DateTime<Utc> {
        // 2026-11-20T00:00:00Z（固定 now 保测试确定性；purge_after 均为显式构造）。
        Utc.with_ymd_and_hms(2026, 11, 20, 0, 0, 0).unwrap()
    }

    /// photo DELETE 回包 `{deleted:true}` 解析（D-VIS-01 硬删确认）。
    #[test]
    fn deleted_flag_dto_parses() {
        let dto: DeletedFlagDto = serde_json::from_str(r#"{"deleted":true}"#).unwrap();
        assert!(dto.deleted);
        let dto2: DeletedFlagDto = serde_json::from_str(r#"{"deleted":false}"#).unwrap();
        assert!(!dto2.deleted);
    }

    /// 到期天数推算 + 即将过期分类（固定 now；边界 7 天=含在本阈值内）。
    #[test]
    fn days_until_purge_and_expiring_classification() {
        let now = fixed_now();
        assert_eq!(
            days_until_purge(Some("2026-11-28T00:00:00.000Z"), now),
            Some(8)
        );
        assert_eq!(
            days_until_purge(Some("2026-11-27T00:00:00.000Z"), now),
            Some(7),
            "7 天边界=≤阈值"
        );
        assert_eq!(
            days_until_purge(Some("2026-11-23T00:00:00.000Z"), now),
            Some(3)
        );
        assert_eq!(
            days_until_purge(Some("2026-11-19T00:00:00.000Z"), now),
            Some(-1),
            "已过期=负值"
        );
        assert_eq!(days_until_purge(None, now), None, "缺失=None");
        assert_eq!(
            days_until_purge(Some("not-a-time"), now),
            None,
            "不可解析=None（禁 panic）"
        );
        // 分类：8 天→不久；7/3/−1 → 即将过期（≤7 含已过期驻留）。
        let soon = |purge: &str| {
            let mut row = sample("p1");
            row.deleted = true;
            row.purge_after = Some(purge.into());
            trash_entry_from_row(row, now).expiring_soon
        };
        assert!(!soon("2026-11-28T00:00:00.000Z"), "8 天不久");
        assert!(soon("2026-11-27T00:00:00.000Z"), "7 天=将过期");
        assert!(soon("2026-11-23T00:00:00.000Z"), "3 天=将过期");
        assert!(soon("2026-11-19T00:00:00.000Z"), "已过期仍驻留=将过期");
    }

    /// now_iso 与 TXT_NOW/%.3fZ 同族格式（可被 days_until_purge 回解）。
    #[test]
    fn now_iso_format_roundtrip() {
        let s = now_iso(fixed_now());
        assert_eq!(s, "2026-11-20T00:00:00.000Z");
        assert_eq!(
            days_until_purge(Some(&s), fixed_now()),
            Some(0),
            "自产时间串可回解"
        );
    }

    /// 本地镜像步：软删三列写入 + purge_after=now+30d（§7.2）；本地无行=false。
    #[tokio::test]
    async fn mirror_deleted_locally_sets_soft_columns() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[sample("p1")])
            .await
            .unwrap();
        let now = fixed_now();
        assert!(mirror_deleted_locally(&pool, "p1", now).await.unwrap());
        let row = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
        assert!(row.deleted, "deleted=1");
        assert!(row.deleted_at.is_some(), "deleted_at 落库");
        assert_eq!(
            row.purge_after.as_deref(),
            Some("2026-12-20T00:00:00.000Z"),
            "purge_after=deleted_at+30d（§7.2）"
        );
        // 本地无该行：false（服务端为真相，禁造行）。
        assert!(!mirror_deleted_locally(&pool, "ghost", now).await.unwrap());
    }

    /// 回收站清单 wrapper：deleted=1 倒序、排 deleted、limit/offset 生效 + 到期推算。
    #[tokio::test]
    async fn list_trash_at_orders_filters_and_projects() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[sample("p1"), sample("p2"), sample("p3")])
            .await
            .unwrap();
        // 两条软删（deleted_at 显式错开保序）；p3 保持存活。
        db::photos::soft_delete(&pool, "p1", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        db::photos::soft_delete(&pool, "p2", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        sqlx::query("UPDATE photos SET deleted_at = ? WHERE id = ?")
            .bind("2026-11-19T10:00:00.000Z")
            .bind("p1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE photos SET deleted_at = ? WHERE id = ?")
            .bind("2026-11-19T12:00:00.000Z")
            .bind("p2")
            .execute(&pool)
            .await
            .unwrap();
        let entries = list_trash_at(&pool, fixed_now(), 10, 0).await.unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|e| e.photo.id.as_str())
                .collect::<Vec<_>>(),
            vec!["p2", "p1"],
            "deleted_at 倒序=后删在前；存活的 p3 排除"
        );
        assert_eq!(entries[0].days_remaining, Some(30));
        assert!(!entries[0].expiring_soon, "剩 30 天不久");
        // limit/offset：limit=1 只取最新；offset=1 跳过 p2。
        let page = list_trash_at(&pool, fixed_now(), 1, 0).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].photo.id, "p2");
        let page2 = list_trash_at(&pool, fixed_now(), 1, 1).await.unwrap();
        assert_eq!(page2[0].photo.id, "p1");
        // 即将过期清单：把 p1 的 purge_after 提前到 3 天后。
        sqlx::query("UPDATE photos SET purge_after = ? WHERE id = ?")
            .bind("2026-11-23T00:00:00.000Z")
            .bind("p1")
            .execute(&pool)
            .await
            .unwrap();
        let soon = expiring_soon(&pool, fixed_now(), 10).await.unwrap();
        assert_eq!(soon.len(), 1, "仅 p1（3 天）进清单");
        assert_eq!(soon[0].photo.id, "p1");
        assert!(soon[0].expiring_soon);
    }

    /// D25 回归：limit=结果截断而非扫描截断——将过期行位于扫描窗口外时
    /// 仍必须进清单（旧实现 limit 传给 list_deleted=过滤前截断→静默漏出）。
    #[tokio::test]
    async fn expiring_soon_limit_is_result_cap_not_scan_cap() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[sample("p1"), sample("p2"), sample("p3")])
            .await
            .unwrap();
        // p1/p2=新删但距到期远（不即将过期）；p3=较早删但 3 天后到期（即将过期）。
        // deleted_at 降序 = p2, p1, p3。
        db::photos::soft_delete(&pool, "p1", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        db::photos::soft_delete(&pool, "p2", "2026-12-21T00:00:00.000Z")
            .await
            .unwrap();
        db::photos::soft_delete(&pool, "p3", "2026-11-23T00:00:00.000Z")
            .await
            .unwrap();
        sqlx::query("UPDATE photos SET deleted_at = ? WHERE id = ?")
            .bind("2026-11-19T10:00:00.000Z") // p1 较早
            .bind("p1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE photos SET deleted_at = ? WHERE id = ?")
            .bind("2026-11-19T12:00:00.000Z") // p2 较晚
            .bind("p2")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE photos SET deleted_at = ? WHERE id = ?")
            .bind("2026-11-18T09:00:00.000Z") // p3 最早（扫描窗口外）
            .bind("p3")
            .execute(&pool)
            .await
            .unwrap();
        // limit=2 只覆盖扫描序前两条（p2/p1 均不即将过期）——旧实现返空（缺陷）。
        let soon = expiring_soon(&pool, fixed_now(), 2).await.unwrap();
        assert_eq!(soon.len(), 1, "p3 虽在扫描窗口外仍须进清单");
        assert_eq!(soon[0].photo.id, "p3");
        // 结果截断：两条即将过期 + limit=1 → 只返 1 条（take 生效）。
        sqlx::query("UPDATE photos SET purge_after = ? WHERE id = ?")
            .bind("2026-11-22T00:00:00.000Z")
            .bind("p1")
            .execute(&pool)
            .await
            .unwrap();
        let capped = expiring_soon(&pool, fixed_now(), 1).await.unwrap();
        assert_eq!(capped.len(), 1, "limit=结果上限");
        assert_eq!(capped[0].photo.id, "p1", "deleted_at 降序下 p1 新于 p3");
        // limit=0 → 空（结果截断语义，非全量）。
        assert!(expiring_soon(&pool, fixed_now(), 0)
            .await
            .unwrap()
            .is_empty());
    }

    /// 还原流程：本地元数据级 + 恒 true 降级标记 + 文案非空；无镜像行=NotFound。
    #[tokio::test]
    async fn restore_photo_metadata_only_with_notice() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[sample("p1")])
            .await
            .unwrap();
        db::photos::soft_delete(&pool, "p1", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        let out = restore_photo(&pool, "p1").await.unwrap();
        assert!(out.restored, "本地镜像行还原");
        assert!(
            out.is_metadata_only_restore,
            "D-VIS-01：降级标记恒 true（禁虚假承诺 100% 可恢复）"
        );
        assert!(!METADATA_ONLY_RESTORE_NOTICE.is_empty(), "降级文案非空");
        let row = db::photos::get_photo(&pool, "p1").await.unwrap().unwrap();
        assert!(!row.deleted, "还原后 deleted=0");
        assert!(row.purge_after.is_none(), "purge_after 清空");
        // 幂等：二次还原同样成功态。
        assert!(restore_photo(&pool, "p1").await.unwrap().restored);
        // 无镜像行：NotFound（无处可还原）。
        assert!(matches!(
            restore_photo(&pool, "ghost").await,
            Err(VisionError::NotFound(_))
        ));
    }

    /// 到期清理：已过期硬删、未到期保留、已还原不动；返回删除行数。
    #[tokio::test]
    async fn purge_expired_now_hard_deletes() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[sample("p1"), sample("p2"), sample("p3")])
            .await
            .unwrap();
        db::photos::soft_delete(&pool, "p1", "2026-11-19T00:00:00.000Z")
            .await
            .unwrap(); // 已过期（<now）
        db::photos::soft_delete(&pool, "p2", "2026-12-30T00:00:00.000Z")
            .await
            .unwrap(); // 未到期
        db::photos::soft_delete(&pool, "p3", "2026-11-19T00:00:00.000Z")
            .await
            .unwrap();
        db::photos::restore(&pool, "p3").await.unwrap(); // 已还原
        assert_eq!(purge_expired_now(&pool, fixed_now()).await.unwrap(), 1);
        assert!(
            db::photos::get_photo(&pool, "p1").await.unwrap().is_none(),
            "过期行硬删"
        );
        assert!(
            db::photos::get_photo(&pool, "p2").await.unwrap().is_some(),
            "未到期保留"
        );
        assert!(
            db::photos::get_photo(&pool, "p3").await.unwrap().is_some(),
            "已还原不动"
        );
    }

    /// 批量还原：逐条编排失败续跑汇总（ghost 条 NotFound 不中断）。
    #[tokio::test]
    async fn batch_restore_continues_on_failure() {
        let pool = pool().await;
        db::photos::upsert_photos(&pool, &[sample("p1"), sample("p2")])
            .await
            .unwrap();
        db::photos::soft_delete(&pool, "p1", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        db::photos::soft_delete(&pool, "p2", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        let sel = PhotoSelection::new(vec!["p1".into(), "ghost".into(), "p2".into()]);
        let summary = batch_restore(&pool, &sel).await.unwrap();
        assert_eq!(summary.ok, 2);
        assert_eq!(summary.failed, 1);
        assert!(!summary.is_all_ok());
        assert!(matches!(
            summary.outcomes[1].error,
            Some(VisionError::NotFound(_))
        ));
        // 失败条不影响成功条：p1/p2 均已还原。
        assert!(
            !db::photos::get_photo(&pool, "p1")
                .await
                .unwrap()
                .unwrap()
                .deleted
        );
        assert!(
            !db::photos::get_photo(&pool, "p2")
                .await
                .unwrap()
                .unwrap()
                .deleted
        );
        // 预检：空集拒绝。
        assert!(matches!(
            batch_restore(&pool, &PhotoSelection::new(vec![])).await,
            Err(VisionError::Validation(_))
        ));
    }
}
