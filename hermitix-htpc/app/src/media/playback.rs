//! 媒体播放会话与控制（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：播放入口/停止、倍速/音轨/跳过片头控制、presign 到期看门狗、auto_skip 轮询。
//! 会话归属与判据口径见 docs/方案文档/系统架构/媒体播放链路接线方案-2026-12-09*.md。

use super::*;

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
pub(super) async fn play_media_item(
    shared: &Arc<BridgeShared>,
    client: &MediaClient,
    media_id: &str,
    label: &str,
    server_url: &str,
    // ㊿+3轮（Q-P17c-B）：**起播位置覆盖**（章节起播 = 显式起点，**优先于**续播起点；None=走续播口径）。
    start_secs_override: Option<i64>,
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
    let start_secs = if let Some(override_secs) = start_secs_override {
        // 章节起播：显式起点优先（**不读**续播起点，避免与用户意图分裂）。
        Some(override_secs as f64)
    } else {
        match ensure_pool(shared).await {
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
        }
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
            // auto_skip 轮询（③步）：1s tick 保证 FM-MED-25「有标记 seek ≤1s」。
            spawn_skip_poller(shared);
            // 进度上报任务（④步）：15s 心跳（契约口径），退出/seek 时另有终报。
            spawn_progress_reporter(shared, server_url.to_string());
            // 终报用的服务端地址快照（停止播放时终报用；同一 Profile 内地址不变）。
            *shared.progress_server_url.lock().unwrap() = Some(server_url.to_string());
            vec![
                MediaEvent::PlaybackState {
                    playing: true,
                    media_id: Some(media_id.to_string()),
                    position_secs: None,
                    duration_secs: None,
                    cache_secs: None,
                    buffering: None,
                },
                // ⑯轮（Q-P43）：顶部栏标题（结构化事件；从基线查，禁 UI 猜标题）。
                MediaEvent::PlaybackTitle {
                    title: playback_title(shared, Some(media_id)),
                },
            ]
        }
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// ⑯轮（Q-P43）：按 media_id 从**媒体基线**查标题（顶部栏用）。
///
/// 查不到 → None（UI 显示「未在播放」，**禁**用 media_id 拼标题——那是编造）。
fn playback_title(shared: &BridgeShared, media_id: Option<&str>) -> Option<String> {
    let media_id = media_id?;
    let baseline = shared.baseline.lock().unwrap();
    baseline
        .iter()
        .find(|item| item.id == media_id)
        .map(|item| item.display_title())
}

/// 停止播放（显式清会话；域层 stop() 走 stdin quit 优雅退出，禁爆音，
/// 见 player/session.rs:255-331）。无会话 → 显式失败（禁静默成功）。
pub(super) async fn stop_playback(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    // 先停看门狗与 auto_skip 轮询（禁其在会话清空后再 tick；await join 防竞态）。
    stop_watchdog(shared).await;
    stop_skip_poller(shared).await;
    stop_progress_reporter(shared).await;
    shared.skip_handled.lock().unwrap().clear();
    *shared.current_speed.lock().unwrap() = 1.0;
    let previous = shared.playing_media_id.lock().unwrap().clone();
    let taken = shared.mpv_session.lock().unwrap().take();
    match taken {
        Some(session) => {
            // **退出终报**（FM-MED-04「退出均落库」）：在会话停掉前取最后位置上报一次。
            // 统一走 report_progress_terminal（唯一实现，禁此处再内联一份——
            // 同一逻辑两处=分叉隐患）。该函数内部取会话读位置，故此处先把会话放回槽。
            *shared.mpv_session.lock().unwrap() = Some(session);
            // server_url 快照**先取出再 await**（临时 MutexGuard 若跨 await → future 失去 Send）。
            let url_snapshot = shared.progress_server_url.lock().unwrap().clone();
            if let Some(url) = url_snapshot {
                report_progress_terminal(shared, &url).await;
            }
            let taken = shared.mpv_session.lock().unwrap().take();
            let Some(mut session) = taken else {
                *shared.playing_media_id.lock().unwrap() = None;
                *shared.progress_server_url.lock().unwrap() = None;
                return vec![
                    MediaEvent::PlaybackState {
                        playing: false,
                        media_id: previous,
                        position_secs: None,
                        duration_secs: None,
                        cache_secs: None,
                        buffering: None,
                    },
                    // ⑯轮（Q-P43）：停止 → 标题栏回「未在播放」。
                    MediaEvent::PlaybackTitle { title: None },
                ];
            };
            session.stop().await;
            *shared.playing_media_id.lock().unwrap() = None;
            *shared.progress_server_url.lock().unwrap() = None;
            *shared.paused.lock().unwrap() = false;
            vec![
                MediaEvent::PlaybackState {
                    playing: false,
                    media_id: previous,
                    position_secs: None,
                    duration_secs: None,
                    cache_secs: None,
                    buffering: None,
                },
                // ⑯轮（Q-P43）：停止 → 标题栏回「未在播放」。
                MediaEvent::PlaybackTitle { title: None },
            ]
        }
        None => vec![failed(label, "无播放会话（请先播放）")],
    }
}

/// 取出会话并优雅停止（单会话纪律复用；无会话=静默 no-op）。
pub(super) async fn stop_session(shared: &BridgeShared) {
    stop_watchdog(shared).await;
    stop_skip_poller(shared).await;
    stop_progress_reporter(shared).await;
    shared.skip_handled.lock().unwrap().clear();
    *shared.current_speed.lock().unwrap() = 1.0;
    let taken = shared.mpv_session.lock().unwrap().take();
    if let Some(mut session) = taken {
        session.stop().await;
    }
    *shared.playing_media_id.lock().unwrap() = None;
}

/// 推进倍速到下一档（FM-MED-28）：档位集合唯一真相=域层 `player::speed_levels`
/// （UI 零依赖域 crate，故由 app 层解析实际倍速）。越界由域层 validate_speed 拒绝。
/// 无会话 → 显式失败（禁静默）。
pub(super) async fn next_speed(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let levels = hermitix_media::player::speed_levels();
    let current = shared.current_speed.lock().unwrap().to_owned();
    let next = levels
        .iter()
        .copied()
        .find(|level| *level > current + f64::EPSILON)
        .unwrap_or_else(|| levels[0]);
    let outcome = session.set_speed(next).await;
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(()) => {
            *shared.current_speed.lock().unwrap() = next;
            vec![MediaEvent::PlaybackControl {
                label: "倍速".to_string(),
                message: format!("{next}"),
            }]
        }
        Err(message) => vec![failed(label, &message)],
    }
}

/// 切换音轨（FM-MED-14）：轨索引非负由域层 validate_track_index 判；
/// 无会话 → 显式失败（禁静默）。
pub(super) async fn set_audio_track(
    shared: &BridgeShared,
    label: &str,
    aid: i64,
) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.set_tracks(Some(aid), None).await;
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(()) => vec![MediaEvent::PlaybackControl {
            label: "音轨".to_string(),
            message: format!("#{aid}"),
        }],
        Err(message) => vec![failed(label, &message)],
    }
}

/// 手动跳过片头（FM-MED-25 有标记 seek；无标记 → 显式失败，禁假跳过）。
pub(super) async fn skip_intro(shared: &BridgeShared, label: &str) -> Vec<MediaEvent> {
    let Some(media_id) = shared.playing_media_id.lock().unwrap().clone() else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "media.db 初始化失败")];
    };
    let mark = match db::marks::get_mark(&pool, &media_id).await {
        Ok(Some(mark)) => mark,
        Ok(None) => return vec![failed(label, "该条目无跳过点标记（无法跳过）")],
        Err(error) => return vec![failed(label, &error.to_string())],
    };
    let Some(intro) = mark.intro_secs.filter(|secs| *secs > 0) else {
        return vec![failed(label, "该条目无片头标记（无法跳过）")];
    };
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.seek_to(intro as f64).await;
    // seek 后位置跳变 → 终报（不等 15s 节流窗口，否则服务端记录的是跳前位置）。
    // 注意：server_url 快照**先取出再 await**（std MutexGuard 禁跨 await 持锁，
    // 且会让 future 失去 Send → 跨线程 spawn 编译失败）。
    if outcome.is_ok() {
        let url = shared.progress_server_url.lock().unwrap().clone();
        if let Some(url) = url {
            report_progress_terminal(shared, &url).await;
        }
    }
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(()) => {
            shared.skip_handled.lock().unwrap().insert(media_id);
            vec![MediaEvent::PlaybackControl {
                label: "跳过片头".to_string(),
                message: String::new(),
            }]
        }
        Err(message) => vec![failed(label, &message)],
    }
}

/// 进度上报节流间隔（秒）：契约层口径 **15s**（04-接口契约-卷C2:64 / 卷C3:32 /
/// 卷C6:51 + 原型 P8 四处一致「15s 节流 + 暂停/退出终报」）。
/// 判据唯一真相在域层 `history::should_report_progress`（禁在 app 层复刻阈值）。
const PROGRESS_TICK_SECS: u64 = 15;

/// 进度上报任务（④步 · FM-MED-04）：每 15s 检查是否该上报当前播放位置。
///
/// 纪律：
/// - 上报队列=**Heartbeat**（域层 record_playback 内定，C5:77「播放心跳」）；
/// - **失败不打断播放**（04 详设:116「不弹框打断播放」）→ 失败仅记 stderr 诊断；
/// - **无位置不上报**（mpv 未打出 AV: 进度行 → position()=None → 禁上报 0 冒充位置）；
/// - 会话为空 → 退出（不自退）。
fn spawn_progress_reporter(shared: &Arc<BridgeShared>, server_url: String) {
    let owned = Arc::clone(shared);
    let handle = owned.handle.clone();
    let task = handle.spawn(async move {
        let mut last_reported: Option<std::time::Instant> = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(PROGRESS_TICK_SECS)).await;
            let Some(media_id) = owned.playing_media_id.lock().unwrap().clone() else {
                return;
            };
            // **暂停期间停发心跳**（位置不变=无信息增量，且持续打服务端；
            // 04-接口契约-卷C2:64 的节流语义=进度变化才上报）。
            if *owned.paused.lock().unwrap() {
                continue;
            }
            // 取会话读位置（不持锁跨 await：std MutexGuard 禁跨 await 持锁）。
            let taken = owned.mpv_session.lock().unwrap().take();
            let Some(session) = taken else {
                return;
            };
            let position = session.position();
            *owned.mpv_session.lock().unwrap() = Some(session);
            let Some((position_secs, duration_secs)) = position else {
                continue;
            };
            let now = std::time::Instant::now();
            if !hermitix_media::history::should_report_progress(last_reported, now, false) {
                continue;
            }
            let Ok(pool) = ensure_pool(&owned).await else {
                continue;
            };
            let tokens = {
                let guard = owned.session.lock().await;
                guard.as_ref().map(|adapter| adapter.tokens())
            };
            let Some(tokens) = tokens else {
                return;
            };
            // ㉗轮（Q-P40）：补报复用**同一令牌库**（克隆 Arc；禁另建无令牌 client → 401）。
            let replay_tokens = tokens.clone();
            let client = match MediaClient::connect_with_tokens(&server_url, tokens).await {
                Ok(client) => client,
                Err(_) => continue,
            };
            let position_i64 = position_secs as i64;
            let duration_i64 = if duration_secs > 0.0 {
                Some(duration_secs as i64)
            } else {
                None
            };
            // ⑯轮（Q-P11）：改用 `record_playback_or_queue`——服务端失败 → **本地双写 + 入补报队列**
            // （进度**不丢**，待重放器补报）；成功 → 直报。两种情况都算「已处理」→ 更新节流窗口
            // （**禁** 15s 一次的无谓重试；补报由重放器负责，Q-P40）。
            match hermitix_media::history::record_playback_or_queue(
                &client,
                &pool,
                &media_id,
                position_i64,
                duration_i64,
            )
            .await
            {
                Ok(hermitix_media::history::PlaybackOutcome::Reported { .. }) => {
                    last_reported = Some(now);
                    // ㉗轮（Q-P40）：**顺带补报**一批（仅在服务端**可达**时——网络不通时
                    // 补报必失败，徒增 attempts）。复用本 tick 的 client（零新增网络构造）。
                    let _ = crate::media::replay::replay_once(
                        &pool,
                        &server_url,
                        Some(replay_tokens.clone()),
                    )
                    .await;
                }
                Ok(hermitix_media::history::PlaybackOutcome::QueuedLocally { error }) => {
                    last_reported = Some(now);
                    eprintln!("[media] 播放进度已本地留存待补报：{error}");
                }
                Err(_) => {
                    // 入队本身失败（DB 故障）→ 不打断播放（禁弹框）；不更新 last_reported → 下个 tick 重试。
                    eprintln!("[media] 播放进度上报失败（不打断播放）");
                }
            }
        }
    });
    *shared.progress_task.lock().unwrap() = Some(task);
}

/// 进度**终报**（退出 / seek 后位置跳变时立即上报一次，不等 15s 节流窗口）。
/// 失败不打断（仅记诊断）。
async fn report_progress_terminal(shared: &BridgeShared, server_url: &str) {
    let Some(media_id) = shared.playing_media_id.lock().unwrap().clone() else {
        return;
    };
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(session) = taken else {
        return;
    };
    let position = session.position();
    *shared.mpv_session.lock().unwrap() = Some(session);
    let Some((position_secs, duration_secs)) = position else {
        return;
    };
    let Ok(pool) = ensure_pool(shared).await else {
        return;
    };
    let tokens = {
        let guard = shared.session.lock().await;
        guard.as_ref().map(|adapter| adapter.tokens())
    };
    let Some(tokens) = tokens else {
        return;
    };
    let Ok(client) = MediaClient::connect_with_tokens(server_url, tokens).await else {
        return;
    };
    let duration_i64 = if duration_secs > 0.0 {
        Some(duration_secs as i64)
    } else {
        None
    };
    // ⑯轮（Q-P11）：终报同样走 `record_playback_or_queue`（失败 → 本地留存待补报，**进度不丢**）。
    let _ = hermitix_media::history::record_playback_or_queue(
        &client,
        &pool,
        &media_id,
        position_secs as i64,
        duration_i64,
    )
    .await;
}

/// 终止进度上报任务（停止/替换播放时调用；禁双上报并存）。
pub(super) async fn stop_progress_reporter(shared: &BridgeShared) {
    let task = shared.progress_task.lock().unwrap().take();
    if let Some(task) = task {
        task.abort();
        let _ = task.await;
    }
}

/// 暂停/继续（⑤步 · F4 底部控制栏「播放暂停」）：
/// 语义=mpv `set pause yes/no`（**不断流、保进度**，同音乐域口径）；
/// **暂停成功时走暂停终报**（契约「暂停/退出终报」，不等 15s 节流窗口）；
/// 「继续」不终报（位置未变，禁双写）。
/// 无会话 → 显式失败（禁静默成功）。
pub(super) async fn set_paused(
    shared: &BridgeShared,
    label: &str,
    paused: bool,
) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.set_paused(paused).await;
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(()) => {
            *shared.paused.lock().unwrap() = paused;
            // 暂停终报（契约要求）；继续不终报（位置未变）。
            if paused {
                let url = shared.progress_server_url.lock().unwrap().clone();
                if let Some(url) = url {
                    report_progress_terminal(shared, &url).await;
                }
            }
            vec![MediaEvent::PlaybackControl {
                label: if paused { "暂停" } else { "继续" }.to_string(),
                message: String::new(),
            }]
        }
        Err(message) => vec![failed(label, &message)],
    }
}

/// 相对跳转（⑧步：F4 §6.2 底部栏 -10s/+10s）。
/// - 无会话 → 显式失败（「无播放会话（请先播放）」，禁静默）；
/// - 位置未知 → 显式提示「位置未知，暂不能快退/快进」（**禁空转 seek**）；
/// - 目标判据在域层 `player::seek_relative_target`（唯一真相，禁在 app 层复刻阈值）。
pub(super) async fn seek_relative(
    shared: &BridgeShared,
    label: &str,
    delta_secs: i64,
) -> Vec<MediaEvent> {
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.seek_relative(delta_secs).await;
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(Some(target)) => vec![MediaEvent::PlaybackControl {
            label: "跳转".to_string(),
            message: format!("{:.0}s", target),
        }],
        Ok(None) => vec![failed(label, "位置未知，暂不能快退/快进")],
        Err(message) => vec![failed(label, &message)],
    }
}

/// 缓冲段读取降频（⑫轮）：property 读取比位置读取**重**（IPC 往返 + 3s 超时风险），
/// 故**不与 1s 位置 tick 同步** → 每 5s 读一次（缓冲段变化慢，降频无感知）。
/// 判据：距上次读缓冲 ≥5s 才读（否则沿用上次值）。
const CACHE_READ_INTERVAL_SECS: u64 = 5;

/// 查询播放位置（⑧步 · 进度条/时间显示的数据源）：
/// 范式镜像音乐域 QueryPosition（**请求驱动**；app 层是请求-响应模型，无常驻事件通道）。
/// 无会话 → 回 playing=false（禁静默无反应）；位置未知 → None（**禁 0 冒充未知**）。
pub(super) async fn query_position(shared: &BridgeShared) -> Vec<MediaEvent> {
    let media_id = shared.playing_media_id.lock().unwrap().clone();
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        *shared.mpv_session.lock().unwrap() = None;
        return vec![MediaEvent::PlaybackState {
            playing: false,
            media_id: None,
            position_secs: None,
            duration_secs: None,
            cache_secs: None,
            buffering: None,
        }];
    };
    let position = session.position();
    // ⑫轮（Q-P16）：读 mpv `cache-duration` property（缓冲段真数据），**降频读**
    // （property 读取含 IPC 往返 + 3s 超时风险；每 1s 读会拖慢位置刷新）。
    // 读失败/超时 → None（**禁猜缓冲**）；距上次读 <5s → 沿用上次值。
    let now = std::time::Instant::now();
    let due = shared
        .last_cache_read
        .lock()
        .unwrap()
        .map(|last| now.duration_since(last).as_secs() >= CACHE_READ_INTERVAL_SECS)
        .unwrap_or(true);
    let cache_secs = if due {
        let value = session.cache_duration().await;
        *shared.last_cache_read.lock().unwrap() = Some(now);
        value
    } else {
        *shared.last_cache_secs.lock().unwrap()
    };
    *shared.last_cache_secs.lock().unwrap() = cache_secs;
    // ㉛轮（Q-P45）：**正在缓冲**态（mpv `paused-for-cache`）——与缓冲秒数**同批次同窗口**读
    // （property 读取含 IPC 往返 + 3s 超时风险 → 禁每 1s 读）；读失败 → None（**禁猜**）。
    let buffering = if due {
        let value = session.paused_for_cache().await;
        value
    } else {
        *shared.last_buffering.lock().unwrap()
    };
    *shared.last_buffering.lock().unwrap() = buffering;
    *shared.mpv_session.lock().unwrap() = Some(session);
    let (position_secs, duration_secs) = match position {
        Some((position, duration)) => (
            Some(position as i64),
            if duration > 0.0 {
                Some(duration as i64)
            } else {
                None
            },
        ),
        None => (None, None),
    };
    vec![MediaEvent::PlaybackState {
        playing: true,
        media_id,
        position_secs,
        duration_secs,
        cache_secs,
        // ㉛轮（Q-P45）：缓冲态（None=未知）→ UI 顶部栏缓冲时**强制常显**。
        buffering,
    }]
}

/// 绝对跳转（⑫轮：F4「进度条 interactive seek」）：目标秒由 UI 按点击比例算出
/// （比例→秒的换算落纯函数 `player::property::seek_target_seconds`，禁 UI 自造阈值）。
/// 无会话 → 显式失败；目标非法（负数）→ 显式失败（禁越界跳转）。
pub(super) async fn seek_to(shared: &BridgeShared, label: &str, secs: i64) -> Vec<MediaEvent> {
    if secs < 0 {
        return vec![failed(label, "跳转目标非法（禁越界）")];
    }
    let taken = shared.mpv_session.lock().unwrap().take();
    let Some(mut session) = taken else {
        return vec![failed(label, "无播放会话（请先播放）")];
    };
    let outcome = session.seek_to(secs as f64).await;
    *shared.mpv_session.lock().unwrap() = Some(session);
    match outcome {
        Ok(()) => vec![MediaEvent::PlaybackControl {
            label: "跳转".to_string(),
            message: format!("{secs}s"),
        }],
        Err(message) => vec![failed(label, &message)],
    }
}

/// 加载媒体详情（⑭轮 · `media.detail` 页；实体 + 元数据双源）。
///
/// - `get_media`（实体，**必需**）失败 → 显式失败（**禁空页**）；
/// - `get_metadata`（元数据，**可选**）失败 / found=false → `metadata=None` →
///   **只渲染实体部分**（禁显示空简介卡）。
///
/// 数据转换在 app 层（域 DTO → UI 自持结构 `MediaDetailData`）——
/// hermitix-ui **零依赖 hermitix-media**，禁 UI 直接引用域类型。
pub(super) async fn load_detail(
    client: &MediaClient,
    label: &str,
    media_id: &str,
) -> Vec<MediaEvent> {
    let item = match hermitix_media::detail::get_media(client, media_id).await {
        Ok(item) => item,
        Err(error) => return vec![failed(label, &error.user_message())],
    };
    // 元数据为**增强**：失败/未找到 → None（仍回实体）。
    let metadata = hermitix_media::detail::get_metadata(client, media_id)
        .await
        .ok()
        .flatten();
    let data = MediaDetailData {
        media_id: item.id.clone(),
        title: item
            .title
            .clone()
            .or_else(|| metadata.as_ref().and_then(|m| m.title_cn.clone())),
        rating_level: item.rating,
        width: item.width,
        height: item.height,
        duration_secs: item.duration,
        overview: metadata.as_ref().and_then(|m| m.overview.clone()),
        genres: metadata.as_ref().and_then(|m| m.genres.clone()),
        director: metadata.as_ref().and_then(|m| m.director.clone()),
        cast_names: metadata.as_ref().and_then(|m| m.cast_names.clone()),
        release_date: metadata.as_ref().and_then(|m| m.release_date.clone()),
        runtime_minutes: metadata.as_ref().and_then(|m| m.runtime),
    };
    vec![MediaEvent::DetailLoaded { data }]
}

/// 加载转码任务列表（⑮轮 · `media.transcode` 页）。
///
/// 数据源：**本地任务表全量**（`transcode::local_all_tasks`）+ **逐任务查服务端状态**
/// （`GET /api/transcode/{taskId}`；非终态任务才查，3s 轮询由 UI 侧触发）。
/// 服务端单查失败 → 保留本地状态（**禁因单任务失败丢整页**）。
pub(super) async fn load_transcode_tasks(
    shared: &BridgeShared,
    client: &MediaClient,
) -> Vec<MediaEvent> {
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed("加载转码任务", "media.db 初始化失败")];
    };
    let rows = match hermitix_media::transcode::local_all_tasks(&pool).await {
        Ok(rows) => rows,
        Err(error) => return vec![failed("加载转码任务", &error.to_string())],
    };
    let mut tasks = Vec::with_capacity(rows.len());
    for row in rows {
        let mut status = row.status.clone();
        let mut progress = None;
        let mut error_msg = None;
        // 非终态任务 → 查服务端（终态任务免网络）。
        if !hermitix_media::transcode::is_terminal(&row.status) {
            if let Ok(remote) = hermitix_media::transcode::status(client, &row.task_id).await {
                status = remote.status.clone();
                progress = remote.progress;
                error_msg = remote.error_msg.clone();
            }
        }
        tasks.push(TranscodeTaskData {
            task_id: row.task_id.clone(),
            item_id: Some(row.media_id.clone()),
            profile: row.profile.clone(),
            status,
            progress,
            error_msg,
        });
    }
    vec![MediaEvent::TranscodeTasks { tasks }]
}

/// 加载转码档位（⑮轮 · **只读**列表；口径=客户端只读，服务端下发）。
pub(super) async fn load_transcode_profiles(client: &MediaClient) -> Vec<MediaEvent> {
    match hermitix_media::transcode::list_profiles(client).await {
        Ok(profiles) => {
            let profiles = profiles
                .into_iter()
                .map(|profile| TranscodeProfileData {
                    id: profile.id.clone(),
                    name: profile.name.clone(),
                    kind: profile.kind.clone(),
                    builtin: profile.builtin,
                })
                .collect();
            vec![MediaEvent::TranscodeProfiles { profiles }]
        }
        Err(error) => vec![failed("加载转码档位", &error.user_message())],
    }
}

/// 提交转码任务（⑮轮）：body = `item_id + profile`（契约盘点 MEDIA-38 订正口径）。
pub(super) async fn submit_transcode(
    shared: &BridgeShared,
    client: &MediaClient,
    label: &str,
    item_id: &str,
    profile_id: &str,
) -> Vec<MediaEvent> {
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "media.db 初始化失败")];
    };
    match hermitix_media::transcode::submit(client, &pool, item_id, Some(profile_id)).await {
        Ok(task_id) => vec![MediaEvent::PlaybackControl {
            label: "提交转码".to_string(),
            message: task_id,
        }],
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// 取消转码任务（⑯轮 · Q-P24）：服务端 DELETE /api/transcode/{taskId} → 本地同步置 canceled。
///
/// 服务端取消失败 → **本地不动**（禁本地假取消：服务端仍在跑，轮询会继续）。
pub(super) async fn cancel_transcode(
    shared: &BridgeShared,
    client: &MediaClient,
    label: &str,
    task_id: &str,
) -> Vec<MediaEvent> {
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "media.db 初始化失败")];
    };
    match hermitix_media::transcode::cancel_remote(client, &pool, task_id).await {
        Ok(status) => vec![MediaEvent::PlaybackControl {
            label: "取消转码".to_string(),
            message: format!("{task_id} -> {status}"),
        }],
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

// ㊲轮（Q-P17d）：位置型书签桥接已拆至 `media/bookmarks.rs`（rule-22 按主题拆分）。

/// 加载观看历史（⑮轮 · `media.history` 页）：全量记录（limit 默认 50，禁 page/size）。
pub(super) async fn load_history(client: &MediaClient) -> Vec<MediaEvent> {
    match hermitix_media::history::fetch_history(client, None).await {
        Ok(records) => {
            let rows = records
                .into_iter()
                .map(|record| HistoryRowData {
                    item_id: record.item_id.clone(),
                    position_secs: record.position_seconds,
                    duration_secs: record.duration_seconds,
                    last_played_at: record.last_played_at.clone(),
                })
                .collect();
            vec![MediaEvent::HistoryRows { rows }]
        }
        Err(error) => vec![failed("加载观看历史", &error.user_message())],
    }
}

/// auto_skip 轮询间隔（秒）：FM-MED-25 要求「有标记 seek ≤1s」→ 1s tick，
/// 保证进入片头区间后最迟 1s 内触发跳过（60s 看门狗粒度不满足该判据）。
pub(super) const SKIP_POLL_INTERVAL_SECS: u64 = 1;

/// auto_skip 轮询任务（③步 · FM-MED-25）：每 1s 取位置 → 读本地 marks →
/// `auto_skip_target` 判据 → 命中片头则 `seek_to(intro)` 并记幂等标记。
///
/// 纪律：会话为空 → 退出（不自退）；`skip_handled` 保证同一 media_id **只跳一次**；
/// seek 失败保留会话（播放可续）但**不记已处理**（下次 tick 可重试）。
pub(super) fn spawn_skip_poller(shared: &Arc<BridgeShared>) {
    let owned = Arc::clone(shared);
    let handle = owned.handle.clone();
    let task = handle.spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(SKIP_POLL_INTERVAL_SECS)).await;
            let Some(media_id) = owned.playing_media_id.lock().unwrap().clone() else {
                return;
            };
            // 幂等防重：该条目本会话已跳过片头 → 不再动作（marks.rs 注释口径：
            // 幂等状态由上层持有，经域层 already_handled 参数传入）。
            if owned.skip_handled.lock().unwrap().contains(&media_id) {
                continue;
            }
            let Ok(pool) = ensure_pool(&owned).await else {
                continue;
            };
            let Ok(Some(mark)) = db::marks::get_mark(&pool, &media_id).await else {
                continue;
            };
            let taken = owned.mpv_session.lock().unwrap().take();
            let Some(mut session) = taken else {
                return;
            };
            // 幂等防重**经域层参数传入**（already_handled），不另设并行判据——
            // 避免「同一概念两处存储」口径分叉（marks.rs 注释：幂等由上层持有）。
            let already = owned.skip_handled.lock().unwrap().contains(&media_id);
            let outcome = session.auto_skip(&mark, already).await;
            *owned.mpv_session.lock().unwrap() = Some(session);
            if let Ok(hermitix_media::player::SkipOutcome::Skipped { .. }) = outcome {
                owned.skip_handled.lock().unwrap().insert(media_id);
            }
        }
    });
    *shared.skip_task.lock().unwrap() = Some(task);
}

/// 终止 auto_skip 轮询任务（停止/替换播放时调用；禁双轮询并存）。
pub(super) async fn stop_skip_poller(shared: &BridgeShared) {
    let task = shared.skip_task.lock().unwrap().take();
    if let Some(task) = task {
        task.abort();
        let _ = task.await;
    }
}

/// 看门狗检查间隔（秒）：到期前 5 分钟判定（link_needs_renew），60s 一次足够及时。
pub(super) const RENEW_WATCHDOG_INTERVAL_SECS: u64 = 60;

/// 启动 presign 到期看门狗（②步）：定时 tick → 会话存在则 `renew_if_needed(replace=true)`
/// （到期重取 play + mpv `loadfile … replace` 真换链，播放不中断）。
///
/// 纪律：
/// - **不自退**：会话被停止/替换后 tick 时发现会话为空即退出循环（禁孤儿任务）；
/// - 换链失败只记录（**presign URL 禁入日志**），不打断播放（mpv 仍持旧链可续到自然结束）；
/// - 看门狗任务句柄入 BridgeShared，停止/替换时 abort（禁双看门狗并存）。
pub(super) fn spawn_renew_watchdog(shared: &Arc<BridgeShared>, server_url: String) {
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
pub(super) async fn stop_watchdog(shared: &BridgeShared) {
    let task = shared.renew_task.lock().unwrap().take();
    if let Some(task) = task {
        task.abort();
        // abort 后 join 等待任务真正退出（避免任务在放回会话途中被丢弃 → 会话丢失）。
        let _ = task.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ④步：进度上报间隔对齐**契约层口径 15s**（04-接口契约-卷C2:64 / 卷C3:32 /
    /// 卷C6:51 + 原型 P8 四处一致「15s 节流 + 暂停/退出终报」）。
    /// 反例锚：R4b 验收总表写「≈30s」（口径差异登记 Q-P9），本实现按契约取 15s。
    #[test]
    fn progress_tick_matches_contract_interval() {
        assert_eq!(
            PROGRESS_TICK_SECS,
            hermitix_media::history::PROGRESS_HEARTBEAT_INTERVAL_SECS,
            "上报间隔须与域层节流判据同源（禁两处各写阈值）"
        );
        assert_eq!(PROGRESS_TICK_SECS, 15, "契约层口径=15s");
    }

    /// ⑤步：暂停终报的节流判据**必须走终报路径**（terminal=true 立即报，
    /// 不受 15s 心跳节流限制）——契约「暂停/退出终报」的核心。
    /// 反例锚：若误用 terminal=false，则暂停后最长 15s 才落库（不满足终报语义）。
    #[test]
    fn pause_terminal_report_bypasses_heartbeat_throttle() {
        let now = std::time::Instant::now();
        assert!(
            hermitix_media::history::should_report_progress(Some(now), now, true),
            "终报须立即上报（不受心跳节流限制）"
        );
        assert!(
            !hermitix_media::history::should_report_progress(Some(now), now, false),
            "心跳在节流窗口内不报"
        );
    }
}
