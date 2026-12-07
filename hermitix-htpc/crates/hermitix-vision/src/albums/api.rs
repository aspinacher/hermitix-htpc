// vision albums api fns (rule-22 split)
use super::dto::*;
use super::mapping::*;
use crate::client::VisionClient;
use crate::client::VisionError;
use crate::db;
use hermitix_net::Queue;
use sqlx::SqlitePool;
use std::future::Future;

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
pub async fn remove_album_local(pool: &SqlitePool, id: &str) -> Result<(), VisionError> {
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
pub async fn project_album_link(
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
pub async fn project_album_unlink(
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
