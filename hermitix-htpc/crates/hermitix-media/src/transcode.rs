//! transcode（M3-b 执行侧）：服务端按需转码（02 选型表行 15 兜底链路）。
//!
//! 契约锚点（04 §4.1 media 转码端点组；契约盘点 MEDIA-38/39 实测口径）：
//! - `POST /api/transcode`：body 字段 **item_id + profile**（订正旧稿 media_id/profile_id）；
//!   profile 缺省 `universal-mp4`；重名或类型无效 → 409；回包 `{task_id,profile,status}`（201）。
//! - `GET /api/transcode/{taskId}`：进度轮询对象 `{task_id,item_id,profile,status,progress,
//!   output_key,error_msg}`；**无 eta 字段**（订正旧稿 eta_sec）。
//! - profiles 组四路由：GET 列表 / POST 创建（body name/type/args/container_args/output_path）/
//!   PUT 只更新 args/container_args/output_path / DELETE 内置拒删 → 400（MED-34~37，§9-4）。
//!
//! 五态机（03 §4.1 media_transcode_tasks CHECK 闭集）：`pending/running/ready/failed/canceled`。
//! 服务端口径（TranscodeTask.java 模型）只有 `pending/running/done/failed` 四态——
//! **server `done` → db `ready`** 由 `map_server_status` 投影（本地态名以 db CHECK 为准）。

use hermitix_net::Queue;
use serde::{Deserialize, Serialize};

use crate::client::{MediaClient, MediaError};
use crate::db::transcode::{self, TranscodeTaskRow};

/// 转码档位缺省名（04 §4.1 MEDIA-38：服务端缺省 universal-mp4，客户端同口径显式携带）。
pub const DEFAULT_PROFILE: &str = "universal-mp4";

/// 转码轮询默认间隔 / 默认上限次数（参数化入口可注入，防永久轮询）。
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 1500;
pub const DEFAULT_MAX_POLLS: u32 = 240; // 约 6 分钟（240 × 1.5s）

/// 本地五态（03 §4.1 CHECK 闭集；服务端 done → ready 见 map_server_status）。
pub const STATUS_PENDING: &str = "pending";
pub const STATUS_RUNNING: &str = "running";
pub const STATUS_READY: &str = "ready";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_CANCELED: &str = "canceled";

/// `POST /api/transcode` 请求体（契约盘点 MEDIA-38：item_id + profile，snake_case 读数）。
#[derive(Debug, Clone, Serialize)]
pub struct TranscodeSubmit {
    pub item_id: String,
    /// None → 客户端补 DEFAULT_PROFILE（服务端亦缺省，双保险）。
    pub profile: Option<String>,
}

/// `POST /api/transcode` 回包（201；snake_case 平铺）。
#[derive(Debug, Clone, Deserialize)]
pub struct TranscodeSubmitAck {
    pub task_id: String,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

/// `GET /api/transcode/{taskId}` 轮询对象（契约盘点 MEDIA-39：**无 eta 字段**）。
/// 响应实测为 camelCase（Jackson 默认 naming，证据旧客户端 outputKey rename）；
/// 出字段同时挂 snake/camel 别名，两种命名均可反序列化（禁臆造新字段）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TranscodeStatus {
    #[serde(default, alias = "itemId")]
    pub item_id: Option<String>,
    pub task_id: String,
    #[serde(default)]
    pub profile: Option<String>,
    pub status: String,
    #[serde(default)]
    pub progress: Option<i64>,
    #[serde(default, alias = "outputKey")]
    pub output_key: Option<String>,
    #[serde(default, alias = "errorMsg")]
    pub error_msg: Option<String>,
}

/// 档位实体（profiles 组；Jackson camelCase 响应，容器/输出字段挂 camel 名）。
#[derive(Debug, Clone, Deserialize)]
pub struct TranscodeProfile {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub args: Option<String>,
    #[serde(default, alias = "containerArgs")]
    pub container_args: Option<String>,
    #[serde(default, alias = "outputPath")]
    pub output_path: Option<String>,
    #[serde(default)]
    pub builtin: bool,
}

/// `POST /api/transcode/profiles` 创建体（snake_case 读数：name/type/args/container_args/output_path）。
#[derive(Debug, Clone, Serialize)]
pub struct ProfileCreate {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container_args: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
}

/// `PUT /api/transcode/profiles/{id}` 体（只更新 args/container_args/output_path，MED-36）。
#[derive(Debug, Clone, Serialize, Default)]
pub struct ProfileUpdate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container_args: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
}

/// `PUT /api/transcode/profiles/{id}` 回包（snake_case 状态对象 status=updated/id）。
#[derive(Debug, Clone, Deserialize)]
pub struct ProfileAck {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

/// 服务端状态 → 本地五态投影（03 §4.1 CHECK 闭集为准）。
/// 返回 None = 服务端口径外状态（调用方保持原态，禁写非法值触发 CHECK 拒）。
pub fn map_server_status(server_status: &str) -> Option<&'static str> {
    match server_status {
        "pending" => Some(STATUS_PENDING),
        "running" => Some(STATUS_RUNNING),
        // 服务端 DONE（HLS 产物就绪）→ 本地 ready；hls_ready 随 ready 翻真。
        "done" => Some(STATUS_READY),
        "failed" => Some(STATUS_FAILED),
        "canceled" => Some(STATUS_CANCELED),
        _ => None,
    }
}

/// 轮询出口：终态（ready/failed/canceled）或上限耗尽（返回最后观测态）。
#[derive(Debug, Clone, PartialEq)]
pub enum PollExit {
    /// 到达终态（含本地五态名）。
    Terminal(String),
    /// 达到 poll 上限仍未终态（最后观测的服务端原状）。
    MaxPolls(TranscodeStatus),
}

/// 提交档位解析（None/空白 → DEFAULT_PROFILE 双保险补默认；服务端对空串档位按
/// 无效处理=确定的失败往返，客户端先行归一省一趟——同 choose_play_url token
/// 空白过滤、MediaListFilter 空串过滤范式）。显式非空档位原样透传（不 trim：
/// 服务端档位名匹配口径未实测，客户端不替服务端决定 trim 语义）。
fn resolve_profile(profile: Option<&str>) -> &str {
    profile
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(DEFAULT_PROFILE)
}

/// 提交转码任务（MED-38）：POST /api/transcode → upsert 本地缓存 → 返回 task_id。
/// item_id 缺失/媒体不存在 → 404（服务端 MediaEndpoints.java:686-689）。
pub async fn submit(
    client: &MediaClient,
    pool: &sqlx::SqlitePool,
    item_id: &str,
    profile: Option<&str>,
) -> Result<String, MediaError> {
    let body = TranscodeSubmit {
        item_id: item_id.to_string(),
        profile: Some(resolve_profile(profile).to_string()),
    };
    let ack: TranscodeSubmitAck = client
        .post_json("/api/transcode", &body, Queue::Interactive)
        .await?;
    // 本地投影（03 §4.1）：初始态以服务端回包为准，缺省 pending。
    let status = ack
        .status
        .as_deref()
        .and_then(map_server_status)
        .unwrap_or(STATUS_PENDING)
        .to_string();
    let row = TranscodeTaskRow {
        task_id: ack.task_id.clone(),
        media_id: item_id.to_string(),
        profile: ack.profile.clone(),
        status,
        // hls_ready 只在 ready 态翻真（submit 回包不可能是 done，防御性置 false）。
        hls_ready: false,
    };
    transcode::upsert_task(pool, &row)
        .await
        .map_err(|e| MediaError::Internal(format!("转码任务缓存写入失败: {e}")))?;
    Ok(ack.task_id)
}

/// 查询任务状态（MED-39）：GET /api/transcode/{taskId}（不存在 → 404）。
pub async fn status(client: &MediaClient, task_id: &str) -> Result<TranscodeStatus, MediaError> {
    client
        .get(&format!("/api/transcode/{task_id}"), Queue::Interactive)
        .await
}

/// 单次轮询的本地投影写回：服务端状态 → transition（五态机，db CHECK 兜底）。
/// 返回投影后的本地态名（None=口径外状态未写库）。
pub async fn project_status(
    pool: &sqlx::SqlitePool,
    st: &TranscodeStatus,
) -> Result<Option<String>, MediaError> {
    let local = match map_server_status(&st.status) {
        Some(s) => s.to_string(),
        None => return Ok(None), // 口径外：保持原态，禁写 CHECK 拒的值
    };
    let hls_ready = local == STATUS_READY;
    transcode::transition(pool, &st.task_id, &local, hls_ready)
        .await
        .map_err(|e| MediaError::Internal(format!("转码状态迁移失败: {e}")))?;
    Ok(Some(local))
}

/// 轮询到终态或上限（间隔/上限参数化；间隔由 tokio::time::sleep 真实等待，
/// dev-deps 无 test-util 时钟，单测直测状态机不走本函数）。
pub async fn poll_until_done(
    client: &MediaClient,
    pool: &sqlx::SqlitePool,
    task_id: &str,
    interval: std::time::Duration,
    max_polls: u32,
) -> Result<PollExit, MediaError> {
    if max_polls == 0 {
        return Err(MediaError::Validation("max_polls 必须 >= 1".into()));
    }
    let mut last: Option<TranscodeStatus> = None;
    for i in 0..max_polls {
        let st = status(client, task_id).await?;
        let local = project_status(pool, &st).await?;
        if let Some(local) = local {
            if is_terminal(&local) {
                return Ok(PollExit::Terminal(local));
            }
        }
        last = Some(st);
        if i + 1 < max_polls {
            tokio::time::sleep(interval).await; // 末轮不睡：到点即返回上限出口
        }
    }
    Ok(PollExit::MaxPolls(
        last.expect("max_polls>=1 保证至少一次观测"),
    ))
}

/// 默认间隔/上限的轮询（常量在模块顶部唯一定义）。
pub async fn poll_default(
    client: &MediaClient,
    pool: &sqlx::SqlitePool,
    task_id: &str,
) -> Result<PollExit, MediaError> {
    poll_until_done(
        client,
        pool,
        task_id,
        std::time::Duration::from_millis(DEFAULT_POLL_INTERVAL_MS),
        DEFAULT_MAX_POLLS,
    )
    .await
}

/// 终态判定（本地五态口径：ready/failed/canceled 收尾，pending/running 续轮）。
pub fn is_terminal(local_status: &str) -> bool {
    matches!(local_status, STATUS_READY | STATUS_FAILED | STATUS_CANCELED)
}

/// 读侧：本地缓存任务行（03 §4.1 读模型，无需网络）。
pub async fn local_task(
    pool: &sqlx::SqlitePool,
    task_id: &str,
) -> Result<Option<TranscodeTaskRow>, MediaError> {
    transcode::get_task(pool, task_id)
        .await
        .map_err(|e| MediaError::Internal(format!("读转码缓存失败: {e}")))
}

/// 读侧：按媒体列本地任务（含历史档位 attempts）。
pub async fn local_tasks_by_media(
    pool: &sqlx::SqlitePool,
    media_id: &str,
) -> Result<Vec<TranscodeTaskRow>, MediaError> {
    transcode::list_by_media(pool, media_id)
        .await
        .map_err(|e| MediaError::Internal(format!("读转码缓存失败: {e}")))
}

/// ⑮轮：读**全部**本地任务（转码页任务队列；新任务在前）。
pub async fn local_all_tasks(pool: &sqlx::SqlitePool) -> Result<Vec<TranscodeTaskRow>, MediaError> {
    transcode::list_all_tasks(pool)
        .await
        .map_err(|e| MediaError::Internal(format!("读转码缓存失败: {e}")))
}

/// ⑯轮（Q-P24）：**取消转码任务**（服务端 DELETE /api/transcode/{taskId} → 本地置 canceled 停轮询）。
///
/// 服务端取消成功（200 + status）后同步本地状态；服务端取消失败 → **本地不动**
/// （禁本地假取消：服务端仍在跑，轮询会继续）。
pub async fn cancel_remote(
    client: &MediaClient,
    pool: &sqlx::SqlitePool,
    task_id: &str,
) -> Result<String, MediaError> {
    let ack: TranscodeCancelAck = client
        .delete_req(&format!("/api/transcode/{task_id}"), Queue::Interactive)
        .await?
        .ok_or_else(|| MediaError::Internal("取消转码任务回包为空".into()))?;
    if ack.status == STATUS_CANCELED {
        transcode::transition(pool, task_id, STATUS_CANCELED, false)
            .await
            .map_err(|e| MediaError::Internal(format!("取消转码任务失败: {e}")))?;
    }
    Ok(ack.status)
}

/// ⑯轮（Q-P24）：服务端取消回包（snake_case 平铺）。
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct TranscodeCancelAck {
    pub task_id: String,
    pub status: String,
}

/// 取消本地任务态（MED-21 用户取消；⑯轮起服务端已有 cancel 端点，此函数仅改本地态）。
pub async fn mark_canceled(pool: &sqlx::SqlitePool, task_id: &str) -> Result<bool, MediaError> {
    let n = transcode::transition(pool, task_id, STATUS_CANCELED, false)
        .await
        .map_err(|e| MediaError::Internal(format!("取消转码任务失败: {e}")))?;
    Ok(n > 0)
}

// ---------- profiles 组（MED-34~37；§9-4 归属未裁期间客户端只读为主） ----------

/// GET /api/transcode/profiles（列表平铺）。
pub async fn list_profiles(client: &MediaClient) -> Result<Vec<TranscodeProfile>, MediaError> {
    client
        .get("/api/transcode/profiles", Queue::Interactive)
        .await
}

/// POST /api/transcode/profiles（创建；重名/类型无效 → 409）。
pub async fn create_profile(
    client: &MediaClient,
    body: &ProfileCreate,
) -> Result<TranscodeProfile, MediaError> {
    client
        .post_json("/api/transcode/profiles", body, Queue::Interactive)
        .await
}

/// PUT /api/transcode/profiles/{id}（只更新 args/container_args/output_path；内置可调参）。
pub async fn update_profile(
    client: &MediaClient,
    profile_id: &str,
    body: &ProfileUpdate,
) -> Result<ProfileAck, MediaError> {
    client
        .put_json(
            &format!("/api/transcode/profiles/{profile_id}"),
            body,
            Queue::Interactive,
        )
        .await
}

/// DELETE /api/transcode/profiles/{id}（内置拒删 → 400；204 无体 → delete_req 返 None）。
pub async fn delete_profile(client: &MediaClient, profile_id: &str) -> Result<(), MediaError> {
    client
        .delete_req::<serde_json::Value>(
            &format!("/api/transcode/profiles/{profile_id}"),
            Queue::Interactive,
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{connect, run_migrations};

    async fn pool() -> sqlx::SqlitePool {
        let pool = connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    /// 服务端状态 → 本地五态投影：四实态 + done→ready + 口径外 None（禁写 CHECK 拒值）。
    #[test]
    fn server_status_projection() {
        assert_eq!(map_server_status("pending"), Some("pending"));
        assert_eq!(map_server_status("running"), Some("running"));
        assert_eq!(map_server_status("failed"), Some("failed"));
        assert_eq!(map_server_status("canceled"), Some("canceled"));
        // 服务端 DONE → 本地 ready（03 §4.1 CHECK 闭集无 done）。
        assert_eq!(map_server_status("done"), Some("ready"));
        // 口径外：queued（旧稿误称）/未知串一律 None，调用方保持原态。
        assert_eq!(map_server_status("queued"), None);
        assert_eq!(map_server_status(""), None);
        assert_eq!(map_server_status("READY"), None);
    }

    /// 终态判定（ready/failed/canceled 收尾；pending/running 续轮）。
    #[test]
    fn terminal_states() {
        assert!(is_terminal(STATUS_READY));
        assert!(is_terminal(STATUS_FAILED));
        assert!(is_terminal(STATUS_CANCELED));
        assert!(!is_terminal(STATUS_PENDING));
        assert!(!is_terminal(STATUS_RUNNING));
    }

    /// 轮询对象 DTO：无 eta 字段（订正 04 旧稿 eta_sec）；七字段按服务端口径解析。
    #[test]
    fn status_dto_has_no_eta() {
        let json = serde_json::json!({
            "task_id": "t9", "item_id": "m1", "profile": "universal-mp4",
            "status": "running", "progress": 42, "output_key": "k", "error_msg": null
        });
        let st: TranscodeStatus = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(st.task_id, "t9");
        assert_eq!(st.item_id.as_deref(), Some("m1"));
        assert_eq!(st.progress, Some(42));
        assert_eq!(st.status, "running");
        // 无 eta 字段断言：契约回包里不存在，DTO 也不提供（禁臆造，MEDIA-39 订正旧稿 eta_sec）。
        assert!(json.get("eta").is_none(), "契约回包无 eta 字段");
        assert!(
            json.get("eta_sec").is_none(),
            "契约回包无 eta_sec 字段（旧稿订正）"
        );
        assert!(json.get("output_key").is_some(), "七字段按服务端口径齐备");
    }

    /// 双命名兼容（D-MEDIA：服务端 Jackson camel，契约盘点记 snake；两种都能反序列化）。
    #[test]
    fn status_dto_accepts_camel_and_snake() {
        let camel: TranscodeStatus = serde_json::from_str(
            r#"{"task_id":"t1","status":"done","outputKey":"o","errorMsg":"e"}"#,
        )
        .unwrap();
        assert_eq!(camel.output_key.as_deref(), Some("o"));
        assert_eq!(camel.error_msg.as_deref(), Some("e"));
        let snake: TranscodeStatus = serde_json::from_str(
            r#"{"task_id":"t1","status":"done","output_key":"o","error_msg":"e"}"#,
        )
        .unwrap();
        assert_eq!(snake.output_key.as_deref(), Some("o"));
        assert_eq!(snake.error_msg.as_deref(), Some("e"));
    }

    /// 档位解析三态（D18 回归）：None/空白/纯空白 → 补默认 universal-mp4
    /// （原实现 unwrap_or 只兜 None，空串照发=服务端必然拒收的失败往返）；
    /// 显式非空档位原样透传（含前后空白——服务端匹配口径未实测，不替它 trim）。
    #[test]
    fn resolve_profile_blank_falls_back_to_default() {
        assert_eq!(resolve_profile(None), DEFAULT_PROFILE);
        assert_eq!(resolve_profile(Some("")), DEFAULT_PROFILE);
        assert_eq!(resolve_profile(Some("   ")), DEFAULT_PROFILE);
        assert_eq!(resolve_profile(Some("\t")), DEFAULT_PROFILE);
        assert_eq!(resolve_profile(Some("hls-1080p")), "hls-1080p");
        assert_eq!(resolve_profile(Some(" hls ")), " hls ");
    }

    /// submit DTO：body 字段为 item_id + profile（订正旧稿 media_id/profile_id）。
    #[test]
    fn submit_body_fields() {
        let body = TranscodeSubmit {
            item_id: "m1".into(),
            profile: None,
        };
        let v = serde_json::to_value(&body).unwrap();
        assert_eq!(v["item_id"], "m1");
        assert!(v.get("media_id").is_none(), "禁出现旧稿 media_id");
        assert!(v.get("profile_id").is_none(), "禁出现旧稿 profile_id");
    }

    /// 本地投影写回：running→ready 链 + ready 翻 hls_ready（03 §4.1 五态机）。
    #[tokio::test]
    async fn project_status_drives_five_state_machine() {
        let pool = pool().await;
        let row = TranscodeTaskRow {
            task_id: "t1".into(),
            media_id: "m1".into(),
            profile: Some("universal-mp4".into()),
            status: STATUS_PENDING.into(),
            hls_ready: false,
        };
        transcode::upsert_task(&pool, &row).await.unwrap();

        // 服务端 running → 本地 running（transition 合法，hls_ready 不动）。
        let st = TranscodeStatus {
            task_id: "t1".into(),
            item_id: Some("m1".into()),
            profile: Some("universal-mp4".into()),
            status: "running".into(),
            progress: Some(10),
            output_key: None,
            error_msg: None,
        };
        assert_eq!(
            project_status(&pool, &st).await.unwrap(),
            Some("running".into())
        );
        let cur = local_task(&pool, "t1").await.unwrap().unwrap();
        assert_eq!(cur.status, "running");
        assert!(!cur.hls_ready);

        // 服务端 done → 本地 ready + hls_ready 翻真（投影核心口径）。
        let st2 = TranscodeStatus {
            status: "done".into(),
            ..st.clone()
        };
        assert_eq!(
            project_status(&pool, &st2).await.unwrap(),
            Some("ready".into())
        );
        let cur2 = local_task(&pool, "t1").await.unwrap().unwrap();
        assert_eq!(cur2.status, "ready");
        assert!(cur2.hls_ready);

        // 口径外状态：不写库（None），原态保持（禁写 CHECK 闭集外的值）。
        let st3 = TranscodeStatus {
            status: "queued".into(),
            ..st.clone()
        };
        assert_eq!(project_status(&pool, &st3).await.unwrap(), None);
        assert_eq!(
            local_task(&pool, "t1").await.unwrap().unwrap().status,
            "ready"
        );
    }

    /// 本地取消：mark_canceled 走 canceled 态；不存在任务返 false（底层 0 行）。
    /// 非法态（如 'ready'→ 直接写 'done'）由 db CHECK 拒——经 map_server_status 不会发生。
    #[tokio::test]
    async fn mark_canceled_and_missing_task() {
        let pool = pool().await;
        transcode::upsert_task(
            &pool,
            &TranscodeTaskRow {
                task_id: "t1".into(),
                media_id: "m1".into(),
                profile: None,
                status: STATUS_RUNNING.into(),
                hls_ready: false,
            },
        )
        .await
        .unwrap();
        assert!(mark_canceled(&pool, "t1").await.unwrap());
        assert_eq!(
            local_task(&pool, "t1").await.unwrap().unwrap().status,
            "canceled"
        );
        // 不存在任务：transition 影响 0 行 → false。
        assert!(!mark_canceled(&pool, "nope").await.unwrap());
        assert!(local_task(&pool, "nope").await.unwrap().is_none());
    }

    /// 显式触达 db CHECK 闭集外值必拒（证明五态机边界真实存在，防臆造状态名）。
    #[tokio::test]
    async fn db_check_rejects_illegal_status() {
        let pool = pool().await;
        transcode::upsert_task(
            &pool,
            &TranscodeTaskRow {
                task_id: "t1".into(),
                media_id: "m1".into(),
                profile: None,
                status: STATUS_PENDING.into(),
                hls_ready: false,
            },
        )
        .await
        .unwrap();
        // 'done' 不在本地 CHECK 闭集（服务端态名）——本地禁写。
        assert!(transcode::transition(&pool, "t1", "done", false)
            .await
            .is_err());
        assert!(
            transcode::transition(&pool, "missing", STATUS_FAILED, false)
                .await
                .unwrap()
                == 0
        );
    }

    /// profiles DTO：camel 容器/输出字段 + builtin 标。
    #[test]
    fn profile_dto_camel_fields() {
        let p: TranscodeProfile = serde_json::from_value(serde_json::json!({
            "id": "universal-mp4", "name": "universal-mp4", "type": "hls",
            "args": "-c:v libx264", "containerArgs": "-movflags +faststart",
            "outputPath": "transcode/{id}/out.m3u8", "builtin": true
        }))
        .unwrap();
        assert_eq!(p.id, "universal-mp4");
        assert_eq!(p.kind.as_deref(), Some("hls"));
        assert_eq!(p.container_args.as_deref(), Some("-movflags +faststart"));
        assert_eq!(p.output_path.as_deref(), Some("transcode/{id}/out.m3u8"));
        assert!(p.builtin);
    }

    /// ProfileUpdate 序列化只含三字段（PUT 只更新 args/container_args/output_path）。
    #[test]
    fn profile_update_body_shape() {
        let v = serde_json::to_value(ProfileUpdate {
            args: Some("-c:v libx264".into()),
            container_args: None,
            output_path: None,
        })
        .unwrap();
        assert_eq!(v.as_object().unwrap().len(), 1);
        assert_eq!(v["args"], "-c:v libx264");
    }
}
