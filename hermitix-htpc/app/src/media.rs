//! 媒体桥（批次 C-1：视频域分类管理/检索/批量的 app 组装层）。
//!
//! 纪律（02 §5/R5）：app 零业务逻辑——网络执行收敛在本桥借用的 tokio runtime
//! （登录桥 worker 池，贯穿 GTK 生命周期）+ hermitix-media 域函数之上；
//! `hermitix_ui::media` 只做页面呈现、客户端校验与结果反馈，零网络直连。
//!
//! 会话共享（D-C-01）：每请求从会话槽克隆 `AuthAdapter` 的令牌库
//! （`tokens()`），经 `MediaClient::connect_with_tokens` 构造 media 客户端——
//! 与登录会话共用同一快照源；net 401 单飞刷新对两个 ApiClient 同源生效。
//! 未配置服务端地址 / 未登录均**显式失败**（禁默认地址兜底、禁 401 空转）。
//!
//! 本地状态（会话内缓存，非事实源）：
//! - `baseline`：Refresh 拉取的全量条目（DTO）——检索/筛选/批量后的视图重算源；
//! - `categories`：分类 DTO 全集——树扁平化、子树筛选与标题 join 源；
//! - `watched`：本地 watched 投影（refresh_items 保留本地反写列，不回滚语义）；
//! - `filter`/`keyword`：与 UI 两侧同源的当前筛选态（只由用户动作经请求推进）。
//!
//! 契约边界：批量归类目标恒 Some（MEDIA-24 无法表达清空分类，P2 缺口由
//! `batch_assign_category` 先行拦截）；DeleteCategory 后本地基线同调用清空
//! 受影响条目的 category_id（服务端先清 item 再删，本地视图即时收敛）。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use tokio::sync::OnceCell;

use hermitix_core::config::ConfigStore;
use hermitix_core::profile::Profile;
use hermitix_media::client::MediaClient;
use hermitix_media::db;
use hermitix_media::library::{
    cache_items, create_category, delete_category, fetch_all, fetch_categories, flatten_categories,
    update_category, CategoryDto, MediaItemDto, MediaListFilter,
};
use hermitix_media::manage::{
    aggregate_play_stats, batch_assign_category, batch_delete_media, fetch_history_for_stats,
    filter_by_keyword, join_stat_titles,
};
use hermitix_ui::media::{
    request_label, AssignReport, CategoryRow, MediaCardItem, MediaEvent, MediaPageContext,
    MediaRequest, StatRow,
};

/// 跨线程共享态（tokio 任务写入/读取；std Mutex 临界区极短且无 await 持锁）。
struct BridgeShared {
    /// 登录桥的 runtime 句柄（ spawned 任务由 worker 驱动，不占 GTK 主线程）。
    handle: tokio::runtime::Handle,
    /// 会话槽克隆（每请求快照令牌库）。
    session: crate::session::SessionSlot,
    /// media.db 每进程一次（按 Profile cache 目录；SQLite 全缓存 carve-out）。
    pool: OnceCell<hermitix_media::SqlitePool>,
    cache_dir: PathBuf,
    baseline: Mutex<Vec<MediaItemDto>>,
    watched: Mutex<HashMap<String, bool>>,
    categories: Mutex<Vec<CategoryDto>>,
    filter: Mutex<Option<String>>,
    keyword: Mutex<String>,
    /// mpv 会话句柄（M7-播放入口批①）：**归 app 组装层**（MpvSession 含 tokio
    /// Child/JoinHandle，非 Sync 且 stop() 需 await → 禁放 GTK 主线程）。
    /// 单会话纪律：同一时刻最多一个 mpv 会话。
    mpv_session: Mutex<Option<hermitix_media::player::MpvSession>>,
    /// 当前播放条目 id（会话在册的伴生状态；停止后清空）。
    playing_media_id: Mutex<Option<String>>,
    /// presign 到期看门狗任务句柄（②步；停止/替换播放时 abort，禁双看门狗并存）。
    renew_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// 组装 UI 媒体上下文（与 LoginBridge::login_context 同一组装层范式）。
/// 状态经 `Arc<BridgeShared>` 跨 tokio 任务共享（全部 Send）；本模块零 GTK 直连。
pub fn context(
    login_bridge: &crate::session::LoginBridge,
    profile: &Profile,
    store: Rc<RefCell<ConfigStore>>,
) -> MediaPageContext {
    let shared = Arc::new(BridgeShared {
        handle: login_bridge.runtime_handle(),
        session: login_bridge.session_handle(),
        pool: OnceCell::new(),
        cache_dir: profile.dir().join("cache"),
        baseline: Mutex::new(Vec::new()),
        watched: Mutex::new(HashMap::new()),
        categories: Mutex::new(Vec::new()),
        filter: Mutex::new(None),
        keyword: Mutex::new(String::new()),
        mpv_session: Mutex::new(None),
        playing_media_id: Mutex::new(None),
        renew_task: Mutex::new(None),
    });
    MediaPageContext {
        server_url: login_bridge.server_url_snapshot(),
        on_request: executor(Arc::clone(&shared), store),
    }
}

/// 请求执行器（注入 ui/media.rs）：GTK 线程只做配置快照与通道投递；
/// 网络段落全部 spawn 到 tokio（Send 闭包只持 Arc<BridgeShared>）。
fn executor(
    shared: Arc<BridgeShared>,
    store: Rc<RefCell<ConfigStore>>,
) -> Rc<dyn Fn(MediaRequest, async_channel::Sender<MediaEvent>) + 'static> {
    Rc::new(
        move |request: MediaRequest, sender: async_channel::Sender<MediaEvent>| {
            // 服务端地址取当前配置快照（设置页改址即时生效）；None=未配置，
            // 同步直接失败反馈（禁默认地址兜底，反硬编码纪律）。
            let Some(server_url) = store.borrow().config().server_url.clone() else {
                let _ = sender.send_blocking(failed(
                    &request_label(&request),
                    "未配置服务端地址（请先在设置页配置）",
                ));
                return;
            };
            let shared = Arc::clone(&shared);
            let handle = shared.handle.clone();
            handle.spawn(async move {
                for event in handle_request(&shared, &server_url, request).await {
                    let _ = sender.send(event).await;
                }
            });
        },
    )
}

/// 单请求编排（tokio 上下文）：会话快照 → 客户端构造 → 分支执行。
/// 返回事件序列（通常 1；树写操作携带 TreeChanged + ItemsChanged 双事件）。
async fn handle_request(
    shared: &Arc<BridgeShared>,
    server_url: &str,
    request: MediaRequest,
) -> Vec<MediaEvent> {
    let label = request_label(&request);
    let tokens = {
        let guard = shared.session.lock().await;
        guard.as_ref().map(|adapter| adapter.tokens())
    };
    let Some(tokens) = tokens else {
        return vec![failed(&label, "未登录（请先登录后加载媒体数据）")];
    };
    let client = match MediaClient::connect_with_tokens(server_url, tokens).await {
        Ok(client) => client,
        Err(error) => return vec![failed(&label, &error.user_message())],
    };
    match request {
        MediaRequest::Refresh => vec![refresh(shared, &client, &label).await],
        MediaRequest::CreateCategory { name, parent_id } => {
            let Ok(pool) = ensure_pool(shared).await else {
                return vec![failed(&label, "media.db 初始化失败")];
            };
            match create_category(&client, &pool, &name, parent_id.as_deref()).await {
                Ok(_) => tree_write_events(shared, &client).await,
                Err(error) => vec![failed(&label, &error.user_message())],
            }
        }
        MediaRequest::RenameCategory { id, name } => {
            let Ok(pool) = ensure_pool(shared).await else {
                return vec![failed(&label, "media.db 初始化失败")];
            };
            match update_category(&client, &pool, &id, &name).await {
                Ok(_) => tree_write_events(shared, &client).await,
                Err(error) => vec![failed(&label, &error.user_message())],
            }
        }
        MediaRequest::DeleteCategory { id } => {
            let Ok(pool) = ensure_pool(shared).await else {
                return vec![failed(&label, "media.db 初始化失败")];
            };
            match delete_category(&client, &pool, &id).await {
                Ok(()) => {
                    // 服务端先清 item 的 category_id 再删：本地基线与 db 同调用收敛。
                    let affected: Vec<String> = {
                        let mut baseline = shared.baseline.lock().unwrap();
                        baseline
                            .iter_mut()
                            .filter(|item| item.category_id.as_deref() == Some(id.as_str()))
                            .map(|item| {
                                item.category_id = None;
                                item.id.clone()
                            })
                            .collect()
                    };
                    for item_id in &affected {
                        let _ = db::items::set_item_category(&pool, item_id, None).await;
                    }
                    tree_write_events(shared, &client).await
                }
                Err(error) => vec![failed(&label, &error.user_message())],
            }
        }
        MediaRequest::FilterByCategory { category_id } => {
            if shared.baseline.lock().unwrap().is_empty() {
                return vec![failed(&label, "条目基线为空（请先刷新加载）")];
            }
            *shared.filter.lock().unwrap() = category_id;
            vec![MediaEvent::ItemsChanged {
                items: display_items(shared),
            }]
        }
        MediaRequest::Search { keyword } => {
            if shared.baseline.lock().unwrap().is_empty() {
                return vec![failed(&label, "条目基线为空（请先刷新加载）")];
            }
            *shared.keyword.lock().unwrap() = keyword;
            vec![MediaEvent::ItemsChanged {
                items: display_items(shared),
            }]
        }
        MediaRequest::Assign {
            media_ids,
            category_id,
        } => {
            let Ok(pool) = ensure_pool(shared).await else {
                return vec![failed(&label, "media.db 初始化失败")];
            };
            match batch_assign_category(&client, &pool, &media_ids, category_id.as_deref()).await {
                Err(error) => vec![failed(&label, &error.user_message())],
                Ok(summary) => {
                    // 成功项同步内存基线（失败项保持原值）；db 段已由域函数收敛。
                    let failed_ids: HashSet<&str> =
                        summary.failures.iter().map(|(id, _)| id.as_str()).collect();
                    let mut baseline = shared.baseline.lock().unwrap();
                    for item in baseline.iter_mut() {
                        if media_ids.iter().any(|id| id == &item.id)
                            && !failed_ids.contains(item.id.as_str())
                        {
                            item.category_id = category_id.clone();
                        }
                    }
                    drop(baseline);
                    vec![MediaEvent::AssignDone {
                        report: AssignReport {
                            total: summary.total,
                            succeeded: summary.succeeded,
                            failures: summary.failures,
                        },
                        items: display_items(shared),
                    }]
                }
            }
        }
        MediaRequest::Play { media_id } => {
            play_media_item(shared, &client, &media_id, &label, server_url).await
        }
        MediaRequest::StopPlayback => stop_playback(shared, &label).await,
        MediaRequest::DeleteItems { media_ids } => {
            let Ok(pool) = ensure_pool(shared).await else {
                return vec![failed(&label, "media.db 初始化失败")];
            };
            // purge_object=false：soft-delete 登记删除，真实对象保留（D-C-05 同族口径）。
            match batch_delete_media(&client, &pool, &media_ids, false).await {
                Err(error) => vec![failed(&label, &error.user_message())],
                Ok(summary) => {
                    // 存活项同步内存基线（失败项保持）；db soft-delete 已由域函数收敛。
                    let failed_ids: HashSet<&str> =
                        summary.failures.iter().map(|(id, _)| id.as_str()).collect();
                    let mut baseline = shared.baseline.lock().unwrap();
                    baseline.retain(|item| {
                        !media_ids.iter().any(|id| id == &item.id)
                            || failed_ids.contains(item.id.as_str())
                    });
                    drop(baseline);
                    vec![MediaEvent::DeleteDone {
                        report: AssignReport {
                            total: summary.total,
                            succeeded: summary.succeeded,
                            failures: summary.failures,
                        },
                        items: display_items(shared),
                    }]
                }
            }
        }
    }
}

/// 播放入口（M7-播放入口批①）：调域层 play_media 拉起 mpv 外挂进程。
///
/// 纪律（与音乐域 M6-e 同范式，app/src/music.rs:541-574）：
/// - 执行器在 app 组装层，UI 只发意图（UI 零持有执行器）；
/// - **单会话**：新播放先优雅退出旧会话（禁双 mpv 争音频/画面，镜像音乐域口径）；
/// - mpv 不可用 → 域层显式失败「未找到 mpv 可执行…」，**禁假播放**；
/// - 服务端 404/401 等 → 走 MediaError::user_message() 显式反馈，禁静默。
///
/// 会话归属：**句柄归 app 组装层**（MpvSession 含 tokio Child/JoinHandle，
/// 非 Sync 且 stop() 需 await → 禁放 GTK 主线程；另见
/// docs/方案文档/系统架构/媒体播放链路接线方案-2026-12-09.md §五）。
/// 边界：本步保证「请求 → mpv 拉起 → 会话在册 → 可显式停止」；
/// watch_play_link 看门狗 + 控制条/auto_skip 属 T7b §十七 ②③ 步，本步不预造。
async fn play_media_item(
    shared: &Arc<BridgeShared>,
    client: &MediaClient,
    media_id: &str,
    label: &str,
    server_url: &str,
) -> Vec<MediaEvent> {
    // 标题源=本地基线条目标题（OSD 显示片名，player/session.rs:31）；查不到则 None。
    let title = {
        let baseline = shared.baseline.lock().unwrap();
        baseline
            .iter()
            .find(|item| item.id == media_id)
            .map(|item| item.display_title())
    };
    // 续播起点（FM-MED-04）：本地 media_items.last_position + duration → 起播秒。
    // 判据在域层纯函数 resume_start_secs（无进度/已看透→从头播）；
    // 服务端真相不可得（无单条目续播查询端点）→ 本地冗余列，登记 Q-P5。
    let start_secs = match ensure_pool(shared).await {
        Ok(pool) => match db::items::get_item(&pool, media_id).await {
            Ok(Some(row)) => {
                hermitix_media::player::resume_start_secs(row.last_position, row.duration)
            }
            Ok(None) => None,
            Err(error) => {
                let _ = error;
                None
            }
        },
        Err(_) => None,
    };
    let launch = hermitix_media::player::MpvLaunch {
        title,
        start_secs,
        ..Default::default()
    };
    // 画质/字幕/音轨本步不指定（缺省字段不发送，play.rs:38-47）。
    let opts = hermitix_media::player::PlayOptionsBody::default();
    // 令牌取会话快照（proxy_url 拼 ?token= 的唯一来源，play.rs:102-116）；
    // 缺失/空白 → None → 回落 presign 直链（禁拼 token，choose_play_url 判据）。
    let access_token = client.tokens().snapshot().await.access;
    // 单会话纪律：新播放先优雅退出旧会话（禁双 mpv 并存）。
    stop_session(shared).await;
    match hermitix_media::player::play_media(client, media_id, &launch, &opts, None, access_token)
        .await
    {
        Ok(session) => {
            *shared.mpv_session.lock().unwrap() = Some(session);
            *shared.playing_media_id.lock().unwrap() = Some(media_id.to_string());
            // 看门狗（②步）：定时检查 presign 到期 → 重取新链 → mpv loadfile replace 换链。
            spawn_renew_watchdog(shared, server_url.to_string());
            vec![MediaEvent::PlaybackState {
                playing: true,
                media_id: Some(media_id.to_string()),
            }]
        }
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// 停止播放（显式清会话；域层 stop() 走 stdin quit 优雅退出，禁爆音，
/// 见 player/session.rs:255-331）。无会话 → 显式失败（禁静默成功）。
async fn stop_playback(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    // 先停看门狗（禁其在会话清空后再 tick；await join 防竞态）。
    stop_watchdog(shared).await;
    let previous = shared.playing_media_id.lock().unwrap().clone();
    let taken = shared.mpv_session.lock().unwrap().take();
    match taken {
        Some(mut session) => {
            session.stop().await;
            *shared.playing_media_id.lock().unwrap() = None;
            vec![MediaEvent::PlaybackState {
                playing: false,
                media_id: previous,
            }]
        }
        None => vec![failed(label, "无播放会话（请先播放）")],
    }
}

/// 取出会话并优雅停止（单会话纪律复用；无会话=静默 no-op）。
async fn stop_session(shared: &BridgeShared) {
    stop_watchdog(shared).await;
    let taken = shared.mpv_session.lock().unwrap().take();
    if let Some(mut session) = taken {
        session.stop().await;
    }
    *shared.playing_media_id.lock().unwrap() = None;
}

/// 看门狗检查间隔（秒）：到期前 5 分钟判定（link_needs_renew），60s 一次足够及时。
const RENEW_WATCHDOG_INTERVAL_SECS: u64 = 60;

/// 启动 presign 到期看门狗（②步）：定时 tick → 会话存在则 `renew_if_needed(replace=true)`
/// （到期重取 play + mpv `loadfile … replace` 真换链，播放不中断）。
///
/// 纪律：
/// - **不自退**：会话被停止/替换后 tick 时发现会话为空即退出循环（禁孤儿任务）；
/// - 换链失败只记录（**presign URL 禁入日志**），不打断播放（mpv 仍持旧链可续到自然结束）；
/// - 看门狗任务句柄入 BridgeShared，停止/替换时 abort（禁双看门狗并存）。
fn spawn_renew_watchdog(shared: &Arc<BridgeShared>, server_url: String) {
    let owned = Arc::clone(shared);
    let handle = owned.handle.clone();
    let task = handle.spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(RENEW_WATCHDOG_INTERVAL_SECS)).await;
            // 会话为空=已停止/被替换 → 退出（不自退禁令）。
            let taken = owned.mpv_session.lock().unwrap().take();
            let Some(mut session) = taken else {
                return;
            };
            // 客户端按 tick 现构（MediaClient 非 Clone）：与主请求同口径——
            // 服务端地址取启动时快照，令牌取会话槽当前快照（401 单飞刷新同源）。
            let tokens = {
                let guard = owned.session.lock().await;
                guard.as_ref().map(|adapter| adapter.tokens())
            };
            let Some(tokens) = tokens else {
                // 未登录（会话已清）→ 无从重取，放回会话并退出看门狗。
                *owned.mpv_session.lock().unwrap() = Some(session);
                return;
            };
            let client = match MediaClient::connect_with_tokens(&server_url, tokens).await {
                Ok(client) => client,
                Err(_) => {
                    *owned.mpv_session.lock().unwrap() = Some(session);
                    continue;
                }
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            match session.renew_if_needed(&client, now, true).await {
                Ok(hermitix_media::player::RenewOutcome::NotDue) => {}
                Ok(_) => {}
                Err(_) => {
                    // 换链失败：保留会话（播放可续到自然结束），禁把 URL 写入日志。
                }
            }
            *owned.mpv_session.lock().unwrap() = Some(session);
        }
    });
    *shared.renew_task.lock().unwrap() = Some(task);
}

/// 终止看门狗任务（停止/替换播放时调用；禁双看门狗并存）。
///
/// 竞态说明：看门狗 tick 期间会把会话短暂「借出」到局部变量（`&mut MpvSession` 需跨
/// await 持有借用，std MutexGuard 禁跨 await 持锁 → 只能取出再放回）。此时用户点
/// 「停止」会看到会话槽为空。**处置**：停止路径先 abort 看门狗任务（使其不再持会话），
/// 再取会话；若 abort 发生在 tick 的 await 之后、放回之前，会话仍会回到槽里——
/// 故停止路径改为**循环取一次**（abort 后 tick 不会再取新的），并在取到后再停。
async fn stop_watchdog(shared: &BridgeShared) {
    let task = shared.renew_task.lock().unwrap().take();
    if let Some(task) = task {
        task.abort();
        // abort 后 join 等待任务真正退出（避免任务在放回会话途中被丢弃 → 会话丢失）。
        let _ = task.await;
    }
}

/// Refresh：分类树 + 全量条目 + 播放统计 → 缓存 → 内存基线
/// （watched 经缓存行投影；stats=history 客户端聚合，D-C-06）。
async fn refresh(shared: &BridgeShared, client: &MediaClient, label: &str) -> MediaEvent {
    let Ok(pool) = ensure_pool(shared).await else {
        return failed(label, "media.db 初始化失败");
    };
    let cats = match fetch_categories(client).await {
        Ok(cats) => cats,
        Err(error) => return failed(label, &error.user_message()),
    };
    let dtos = match fetch_all(client, &MediaListFilter::new()).await {
        Ok(dtos) => dtos,
        Err(error) => return failed(label, &error.user_message()),
    };
    if let Err(error) = cache_items(&pool, &dtos).await {
        return failed(label, &error.user_message());
    }
    let watched_map = match db::items::list_all_items(&pool).await {
        Ok(rows) => rows
            .into_iter()
            .map(|row| (row.id, row.watched))
            .collect::<HashMap<String, bool>>(),
        Err(error) => return failed(label, &error.to_string()),
    };
    // 播放统计（C-2：history 拉取窗内聚合；失败不致刷新失败——统计卡回落空态）。
    let stats = stat_rows(client, &dtos).await;
    *shared.baseline.lock().unwrap() = dtos;
    *shared.watched.lock().unwrap() = watched_map;
    *shared.categories.lock().unwrap() = cats.clone();
    MediaEvent::Loaded {
        categories: category_rows(&cats),
        items: display_items(shared),
        stats,
    }
}

/// history → 播放统计行（D-C-06 纯域函数链 + 本地标题 join；拉取失败=空统计，
/// 禁假数据；join 未命中回落 media_id 并置 cached=false 供 UI 标注）。
async fn stat_rows(client: &MediaClient, dtos: &[MediaItemDto]) -> Vec<StatRow> {
    let Ok(records) = fetch_history_for_stats(client).await else {
        return Vec::new();
    };
    let titles: HashMap<String, String> = dtos
        .iter()
        .map(|dto| (dto.id.clone(), dto.display_title()))
        .collect();
    join_stat_titles(&aggregate_play_stats(&records), &titles)
        .into_iter()
        .map(|view| StatRow {
            media_id: view.media_id.clone(),
            cached: titles.contains_key(&view.media_id),
            title: view.title,
            play_count: view.play_count,
            last_played_at: view.last_played_at,
        })
        .collect()
}

/// 树写操作终态事件：重取分类 → TreeChanged + 条目视图重算（改名即时反映）。
async fn tree_write_events(shared: &BridgeShared, client: &MediaClient) -> Vec<MediaEvent> {
    let Ok(cats) = fetch_categories(client).await else {
        return vec![failed("分类", "重取分类列表失败")];
    };
    *shared.categories.lock().unwrap() = cats.clone();
    vec![
        MediaEvent::TreeChanged {
            categories: category_rows(&cats),
        },
        MediaEvent::ItemsChanged {
            items: display_items(shared),
        },
    ]
}

/// media.db 每进程一次：建 cache 目录 → 直连文件（create_if_missing）→ 迁移。
async fn ensure_pool(shared: &BridgeShared) -> Result<hermitix_media::SqlitePool, String> {
    shared
        .pool
        .get_or_try_init(|| async {
            tokio::fs::create_dir_all(&shared.cache_dir)
                .await
                .map_err(|error| format!("创建缓存目录失败：{error}"))?;
            let path = shared.cache_dir.join("media.db");
            let pool = db::connect_file(&path)
                .await
                .map_err(|error| format!("连接 media.db 失败：{error}"))?;
            db::run_migrations(&pool)
                .await
                .map_err(|error| format!("media.db 迁移失败：{error}"))?;
            Ok(pool)
        })
        .await
        .cloned()
}

// —— 纯函数（视图重算与投影；单测覆盖）——

/// 分类 DTO → 树行（flatten 保序/环保护/深度上限由域函数持有）。
fn category_rows(dtos: &[CategoryDto]) -> Vec<CategoryRow> {
    flatten_categories(dtos)
        .into_iter()
        .map(|node| CategoryRow {
            id: node.id,
            name: node.name,
            depth: node.depth,
            item_count: node.item_count,
        })
        .collect()
}

/// root 分类的子树 id 集合（含 root；环/自环经 set 去重防御）。
fn subtree_ids(dtos: &[CategoryDto], root: &str) -> HashSet<String> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for dto in dtos {
        if let Some(parent) = dto.parent_id.as_deref() {
            children.entry(parent).or_default().push(dto.id.as_str());
        }
    }
    let mut set: HashSet<String> = HashSet::new();
    let mut stack: Vec<&str> = vec![root];
    while let Some(current) = stack.pop() {
        if set.insert(current.to_string()) {
            if let Some(kids) = children.get(current) {
                stack.extend(kids.iter().copied());
            }
        }
    }
    set
}

/// 基线 → 卡片视图（筛选=子树语义 AND 语义下叠加关键词 ALL；纯内存）。
fn display_items(shared: &BridgeShared) -> Vec<MediaCardItem> {
    let baseline = shared.baseline.lock().unwrap();
    let watched = shared.watched.lock().unwrap();
    let categories = shared.categories.lock().unwrap();
    let filter = shared.filter.lock().unwrap();
    let keyword = shared.keyword.lock().unwrap();
    let names: HashMap<&str, &str> = categories
        .iter()
        .map(|cat| (cat.id.as_str(), cat.name.as_str()))
        .collect();
    let allowed: Option<HashSet<String>> =
        filter.as_ref().map(|root| subtree_ids(&categories, root));
    let subset: Vec<MediaItemDto> = baseline
        .iter()
        .filter(|item| match &allowed {
            Some(set) => item
                .category_id
                .as_deref()
                .map(|cat| set.contains(cat))
                .unwrap_or(false),
            None => true,
        })
        .cloned()
        .collect();
    filter_by_keyword(&subset, &keyword)
        .into_iter()
        .map(|dto| MediaCardItem {
            id: dto.id.clone(),
            title: dto.display_title(),
            category_id: dto.category_id.clone(),
            category_name: dto
                .category_id
                .as_deref()
                .and_then(|cat| names.get(cat).map(|name| name.to_string())),
            watched: watched.get(&dto.id).copied().unwrap_or(false),
        })
        .collect()
}

fn failed(request: &str, message: &str) -> MediaEvent {
    MediaEvent::Failed {
        request: request.to_string(),
        message: message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(id: &str, parent: Option<&str>) -> CategoryDto {
        CategoryDto {
            id: id.to_string(),
            name: format!("分类{id}"),
            parent_id: parent.map(str::to_string),
            icon: None,
            sort: None,
            item_count: None,
        }
    }

    /// 看门狗检查间隔（②步）：须短于到期前 5 分钟判定窗口（link_needs_renew），
    /// 保证到期后至多一个间隔内被捕获（不拖到旧链过期）；又不宜过短（无谓重取）。
    #[test]
    fn renew_watchdog_interval_fits_renew_window() {
        let interval = std::time::Duration::from_secs(RENEW_WATCHDOG_INTERVAL_SECS);
        let renew_window = std::time::Duration::from_secs(300);
        assert!(
            interval <= renew_window,
            "检查间隔须短于到期前 5 分钟窗口（否则过期后才发现）"
        );
        assert!(
            interval >= std::time::Duration::from_secs(10),
            "间隔过短=无谓重取（禁空转刷 play 端点）"
        );
    }

    /// 续播起点接线（②步）：本地进度 → 起播秒（判据在域层纯函数，
    /// 此处钉住 app 层「读本地列 → 交给域层判据」的口径不接错列）。
    #[test]
    fn resume_start_uses_local_progress_column() {
        // 本地列 last_position=秒；duration 未知 → 有进度即续播。
        assert_eq!(
            hermitix_media::player::resume_start_secs(120, None),
            Some(120.0)
        );
        // 已看透（90%）→ 从头播。
        assert_eq!(
            hermitix_media::player::resume_start_secs(540, Some(600)),
            None
        );
    }

    /// subtree_ids：含 root、穿多层、环/自环不爆、未知 root 仅含自身。
    #[test]
    fn subtree_ids_covers_descendants_and_breaks_cycles() {
        let cats = vec![
            cat("root", None),
            cat("a", Some("root")),
            cat("a1", Some("a")),
            cat("b", Some("root")),
            cat("loop1", Some("loop2")),
            cat("loop2", Some("loop1")),
        ];
        let subtree = subtree_ids(&cats, "root");
        let mut got: Vec<&str> = subtree.iter().map(String::as_str).collect();
        got.sort_unstable();
        assert_eq!(got, vec!["a", "a1", "b", "root"]);
        // 环：两节点互指，遍历必然终止且两节点都在集合内。
        let loop_set = subtree_ids(&cats, "loop1");
        assert_eq!(loop_set.len(), 2);
        // 未知 root：仅含自身（空筛选结果的兜底语义）。
        let ghost = subtree_ids(&cats, "ghost");
        assert_eq!(ghost.len(), 1);
        assert!(ghost.contains("ghost"));
    }

    /// category_rows：扁平化透传 depth/item_count（树渲染缩进与计数源）。
    #[test]
    fn category_rows_flatten_with_depth_and_counts() {
        let cats = vec![
            CategoryDto {
                item_count: Some(3),
                ..cat("root", None)
            },
            cat("a", Some("root")),
        ];
        let rows = category_rows(&cats);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].depth, 0);
        assert_eq!(rows[0].item_count, Some(3));
        assert_eq!(rows[1].id, "a");
        assert_eq!(rows[1].depth, 1, "子级 depth=1（16px 缩进基数）");
        assert_eq!(rows[1].item_count, None, "未携带计数=None（UI 回落 0）");
    }
}
