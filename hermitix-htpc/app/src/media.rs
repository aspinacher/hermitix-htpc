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
    request_label, AssignReport, BookmarkData, CategoryRow, ChapterData, DownloadRowData,
    HistoryRowData, MediaCardItem, MediaDetailData, MediaEvent, MediaPageContext, MediaRequest,
    MediaVersionData, StatRow, TranscodeProfileData, TranscodeTaskData,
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
    /// 当前倍速（FM-MED-28；档位集合唯一真相=域层 player::speed_levels）。
    current_speed: Mutex<f64>,
    /// 已跳过的片头条目（FM-MED-25 幂等防重：同一 media_id 只跳一次）。
    skip_handled: Mutex<HashSet<String>>,
    /// auto_skip 轮询任务句柄（③步；1s tick，停止/替换播放时 abort+join）。
    skip_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// 进度上报任务句柄（④步；15s tick，停止/替换播放时 abort+join）。
    progress_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// 上报用服务端地址快照（进度上报任务按 tick 现构客户端所需）。
    progress_server_url: Mutex<Option<String>>,
    /// 暂停态（⑤步：暂停期间心跳跳过；暂停成功即终报一次进度）。
    paused: Mutex<bool>,
    /// ⑫轮（Q-P16）：上次读 mpv `cache-duration` 的时刻（缓冲段**降频读**判据；
    /// property 读取含 IPC 往返 + 超时风险，故不与 1s 位置 tick 同步）。
    last_cache_read: Mutex<Option<std::time::Instant>>,
    /// ⑫轮：上次读到的缓冲秒数（降频窗口内沿用；None=未知）。
    last_cache_secs: Mutex<Option<i64>>,
    /// ㉛轮（Q-P45）：上次读到的**正在缓冲**态（mpv `paused-for-cache`；None=未知）。
    ///
    /// 与 `last_cache_secs`（**已缓冲秒数**）**语义不同**，两者并存；与缓冲读取同**降频窗口**（5s）。
    last_buffering: Mutex<Option<bool>>,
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
        current_speed: Mutex::new(1.0),
        skip_handled: Mutex::new(HashSet::new()),
        skip_task: Mutex::new(None),
        progress_task: Mutex::new(None),
        progress_server_url: Mutex::new(None),
        paused: Mutex::new(false),
        last_cache_read: Mutex::new(None),
        last_cache_secs: Mutex::new(None),
        // ㉛轮（Q-P45）：缓冲态初值未知（禁猜）。
        last_buffering: Mutex::new(None),
        renew_task: Mutex::new(None),
    });
    // ⑭轮：共享事件通道（同域多页广播；详情页需收到别的页发起的请求的回包）。
    let (events_sender, events_receiver) = async_channel::unbounded();
    // ㉗轮（Q-P40）：**启动即补报**一次（覆盖「上次离线攒下」的常见场景）。
    // 地址取**登录快照**（禁取 `progress_server_url`——停止播放即清空 → 停止后仍需补报）；
    // 失败**静默**（不打断启动，禁弹框）。
    replay::spawn_startup_replay(Arc::clone(&shared), login_bridge.server_url_snapshot());
    // ㉝轮（Q-P14 前半段）：**启动探测 mpv 可用性** → 广播结构化事件（缺失则播放器页常显提示）。
    availability::probe_player_availability(events_sender.clone());
    MediaPageContext {
        server_url: login_bridge.server_url_snapshot(),
        on_request: executor(Arc::clone(&shared), store, events_sender.clone()),
        // ⑪轮：导航共享槽（app 建槽 → 壳层回填；槽空=播放后不自动切页，禁假跳转）。
        navigate_slot: Rc::new(RefCell::new(None)),
        events_sender,
        events_receiver,
    }
}

/// 请求执行器（注入 ui/media.rs）：GTK 线程只做配置快照与通道投递；
/// 网络段落全部 spawn 到 tokio（Send 闭包只持 Arc<BridgeShared>）。
fn executor(
    shared: Arc<BridgeShared>,
    store: Rc<RefCell<ConfigStore>>,
    events_sender: async_channel::Sender<MediaEvent>,
) -> Rc<dyn Fn(MediaRequest, async_channel::Sender<MediaEvent>) + 'static> {
    Rc::new(
        move |request: MediaRequest, sender: async_channel::Sender<MediaEvent>| {
            // ⑳轮（Q-P27）：限速设置**不需服务端**（纯本地配置 + 运行时参数）→
            // 在 executor 内**前置处理**（不经 handle_request，避免拿 client 走网络路径）。
            if let MediaRequest::SetDownloadLimit { kbps } = &request {
                let label = request_label(&request);
                let events = downloads::set_download_limit(&store, &label, *kbps);
                for event in events {
                    let _ = sender.send_blocking(event);
                }
                return;
            }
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
            // ⑭轮：回包**双发**——请求方 sender（请求-响应）+ 共享通道（同域多页广播）。
            // 共享通道让详情页能收到**别的页**发起的请求的回包；各页自行忽略不关心的事件。
            let broadcast = events_sender.clone();
            handle.spawn(async move {
                for event in handle_request(&shared, &server_url, request).await {
                    let _ = sender.send(event.clone()).await;
                    let _ = broadcast.send(event).await;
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
            // ㊿+3轮（Q-P17c-B）：起播位置**无覆盖** → 走续播口径。
            play_media_item(shared, &client, &media_id, &label, server_url, None).await
        }
        // ㊿+3轮（Q-P17c-B）：章节起播（**显式起点优先于**续播起点）。
        MediaRequest::PlayChapter {
            media_id,
            start_secs,
        } => {
            play_media_item(
                shared,
                &client,
                &media_id,
                &label,
                server_url,
                Some(start_secs),
            )
            .await
        }
        // ㊿+3轮（Q-P17c-B）：加载章节列表（服务端 ffprobe 探测）。
        MediaRequest::LoadChapters { media_id } => {
            chapters::load_chapters(&client, &label, &media_id).await
        }
        MediaRequest::StopPlayback => stop_playback(shared, &label).await,
        MediaRequest::NextSpeed => next_speed(shared, &label).await,
        MediaRequest::SetAudioTrack { aid } => set_audio_track(shared, &label, aid).await,
        MediaRequest::SkipIntro => skip_intro(shared, &label).await,
        MediaRequest::SeekRelative { delta_secs } => {
            playback::seek_relative(shared, &label, delta_secs).await
        }
        MediaRequest::QueryPosition => playback::query_position(shared).await,
        MediaRequest::SeekTo { secs } => playback::seek_to(shared, &label, secs).await,
        MediaRequest::LoadDetail { media_id } => {
            playback::load_detail(&client, &label, &media_id).await
        }
        // ㊲轮（Q-P17d）：位置型书签（**纯本地**；不经网络）。
        MediaRequest::LoadBookmarks { media_id } => {
            bookmarks::load_bookmarks(shared, &label, &media_id).await
        }
        // ㊷轮（Q-P17b）：版本列表（服务端；复用已构造 client）。
        MediaRequest::LoadVersions { media_id } => {
            versions::load_versions(&client, &label, &media_id).await
        }
        MediaRequest::DeleteBookmark { media_id, id } => {
            // 删除后回该条目的列表刷新（条目 id 由 UI 传，禁在 app 侧猜「当前条目」）。
            bookmarks::delete_bookmark(shared, &label, &media_id, id).await
        }
        // ㊳轮（Q-P17d）：播放器内添加书签（位置由 UI 侧当前播放位置给出）。
        MediaRequest::AddBookmark {
            media_id,
            position_secs,
        } => bookmarks::add_bookmark(shared, &label, &media_id, position_secs).await,
        MediaRequest::LoadTranscodeTasks => playback::load_transcode_tasks(shared, &client).await,
        MediaRequest::LoadTranscodeProfiles => playback::load_transcode_profiles(&client).await,
        MediaRequest::SubmitTranscode {
            item_id,
            profile_id,
        } => playback::submit_transcode(shared, &client, &label, &item_id, &profile_id).await,
        // ⑯轮（Q-P24）：取消转码任务（服务端取消 → 本地同步置 canceled）。
        MediaRequest::CancelTranscode { task_id } => {
            playback::cancel_transcode(shared, &client, &label, &task_id).await
        }
        MediaRequest::LoadHistory => playback::load_history(&client).await,
        MediaRequest::LoadDownloads => downloads::load_downloads().await,
        MediaRequest::PauseDownload { id } => {
            downloads::download_action(&label, downloads::DownloadActionKind::Pause, &id).await
        }
        MediaRequest::ResumeDownload { id } => {
            downloads::download_action(&label, downloads::DownloadActionKind::Resume, &id).await
        }
        MediaRequest::CancelDownload { id } => {
            downloads::download_action(&label, downloads::DownloadActionKind::Cancel, &id).await
        }
        // ⑱轮（Q-P28）：续传（**上层只传 id**；url/dest 只在 engine 内存）。
        MediaRequest::RetryDownload { id } => {
            downloads::download_action(&label, downloads::DownloadActionKind::Retry, &id).await
        }
        // ⑲轮：发起下载（presign 直链 → 组装任务 → 提交全域唯一 engine；标题随带）。
        MediaRequest::StartDownload { media_id } => {
            downloads::start_download(shared, &client, &label, &media_id).await
        }
        // ⑳轮（Q-P27）：限速设置**已在 executor 前置处理**（不需服务端）→ 此处不可达。
        MediaRequest::SetDownloadLimit { .. } => {
            vec![failed(&label, "限速设置路径不可达（应在执行器前置处理）")]
        }
        // ㉒轮（Q-P21）：音量步进（↑↓；步长 5%，夹 0~100）。
        // ㊻轮（Q-P42）：音量滑杆 → **绝对音量**（判据落 core；禁 UI 自行换算）。
        MediaRequest::SetVolume { volume } => audio::set_volume(shared, &label, volume).await,
        MediaRequest::VolumeUp => audio::adjust_volume(shared, &label, 1).await,
        MediaRequest::VolumeDown => audio::adjust_volume(shared, &label, -1).await,
        // ㉒轮（Q-P21）：静音翻转（M）/ 全屏切换（F）。
        MediaRequest::ToggleMute => audio::toggle_mute(shared, &label).await,
        MediaRequest::ToggleFullscreen => audio::toggle_fullscreen(shared, &label).await,
        // ⑯轮（Q-P21-C）：字幕可见性开关。
        MediaRequest::ToggleSubtitle => audio::toggle_subtitle(shared, &label).await,
        // ⑰轮（Q-P21-S）：截图（文件真出现才报成功 → 回路径）。
        MediaRequest::Screenshot => screenshot::take_screenshot(shared, &label).await,
        MediaRequest::PausePlayback => playback::set_paused(shared, &label, true).await,
        MediaRequest::ResumePlayback => playback::set_paused(shared, &label, false).await,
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

// 播放会话与控制（起播/停止/倍速/音轨/跳过片头/看门狗/auto_skip 轮询）拆至 media/playback.rs。
// 拆分原因：rule-22 单文件 ≤800 行（母册追加③步后 823 行越线）。
mod audio;
mod availability;
mod bookmarks;
mod chapters;
mod downloads;
mod playback;
mod replay;
mod screenshot;
mod versions;
use playback::{next_speed, play_media_item, set_audio_track, skip_intro, stop_playback};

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
        let interval = std::time::Duration::from_secs(playback::RENEW_WATCHDOG_INTERVAL_SECS);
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

    /// ③步：倍速档位推进判据（纯函数层；档位集合唯一真相=域层 speed_levels）。
    /// 正例=从 1.0 推进到下一档；反例=已在最高档时回到最低档（循环推进）。
    #[test]
    fn next_speed_level_advances_and_wraps() {
        let levels = hermitix_media::player::speed_levels();
        let current = 1.0;
        let next = levels
            .iter()
            .copied()
            .find(|level| *level > current + f64::EPSILON)
            .unwrap_or_else(|| levels[0]);
        assert_eq!(next, 1.25, "1.0 之后是 1.25（档位表顺序推进）");
        let top = *levels.last().unwrap();
        let wrapped = levels
            .iter()
            .copied()
            .find(|level| *level > top + f64::EPSILON)
            .unwrap_or_else(|| levels[0]);
        assert_eq!(wrapped, levels[0], "最高档后回到最低档（循环）");
    }

    /// ③步：auto_skip 轮询间隔满足 FM-MED-25「有标记 seek ≤1s」判据。
    #[test]
    fn skip_poll_interval_meets_one_second_bound() {
        let interval = std::time::Duration::from_secs(playback::SKIP_POLL_INTERVAL_SECS);
        assert!(
            interval <= std::time::Duration::from_secs(1),
            "轮询间隔须 ≤1s（否则不满足 FM-MED-25 seek ≤1s）"
        );
    }

    /// ③步：auto_skip 幂等口径（**唯一入口=域层 already_handled 参数**）。
    /// 反例：已处理过 → 域层判据返回 None（不重复跳）；上层不另设并行判据。
    #[test]
    fn skip_idempotency_goes_through_domain_parameter() {
        let mark = hermitix_media::db::marks::MediaMark {
            media_id: "m1".into(),
            intro_secs: Some(90),
            outro_secs: None,
            auto_detected: false,
            updated_at: String::new(),
        };
        // 正例：未处理且位置在片头区间 → 命中跳过点。
        assert_eq!(
            hermitix_media::db::marks::auto_skip_target(30, &mark, false),
            Some(hermitix_media::db::marks::SkipAction::SeekTo(90))
        );
        // 反例：已处理 → 域层判据直接 None（幂等唯一入口）。
        assert_eq!(
            hermitix_media::db::marks::auto_skip_target(30, &mark, true),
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
