//! 音乐域曲库桥（2026-12-05 首批：检索 + 收藏；2026-12-06 M6-d 增歌单批：歌单清单/曲目本地读/新建/删除/加曲/移曲；播放后端未接线）。
//!
//! 纪律（02 §5/R5）：app 零业务逻辑——网络执行收敛在本桥借用的 tokio runtime
//! （登录桥 worker 池）+ hermitix-music 域函数之上；hermitix_ui::music 只做
//! 列表呈现、收藏开关与结果反馈，零网络直连。
//!
//! 会话共享（D-C-01 同族）：每请求从会话槽克隆 AuthAdapter 令牌库，经
//! MusicClient::connect_with_tokens 构造（域层 current_user_id 从令牌库取
//! user_id——收藏写/收藏读均 per-user，D-MUS-01 读口不越界）。
//!
//! 读侧编排（域函数自带本地优先）：
//! - 检索：refresh_tracks_search（服务端滚动翻页 upsert 镜像）+ search_local
//!   （本地 LIKE 读；离线可搜既有镜像）；
//! - 收藏：list_favorites（best-effort 刷新 + 本地联查，他人曲目不越界展示）。
//! - 写侧：add_favorite/remove_favorite（本地累积先行 + outbox + 在线 ack 尽力
//!   ——断网亦本地生效，重连经 sync 收敛）。
//!
//! 边界：**播放不接线**——域 AudioOutput 仅有测试替身，本桥无任何播放请求
//! （UI 按钮恒 disabled + 态行明示），禁假播放。

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use tokio::sync::OnceCell;

use hermitix_core::config::ConfigStore;
use hermitix_core::profile::Profile;
use hermitix_music::client::MusicClient;
use hermitix_music::db;
use hermitix_music::player::AudioExclusiveGuard;
use hermitix_music::{library, playlists, SqlitePool};
use hermitix_ui::music::{
    AlbumItem, ArtistItem, MusicEvent, MusicPageContext, MusicRequest, MusicRequestFn, TrackItem,
};

#[cfg(all(feature = "music", feature = "media"))]
use crate::music_backend::{MpvAudioOutput, MpvMusicSession};

/// 本地检索单页 limit（契约 clamp 1..500 默认 50；=域 tracks::DEFAULT_LIMIT）。
const SEARCH_LIMIT: i64 = 50;

/// 跨 tokio 任务共享态（std Mutex 临界区极短且无 await 持锁）。
struct BridgeShared {
    /// 登录桥 runtime 句柄。
    handle: tokio::runtime::Handle,
    /// 会话槽克隆（每请求快照令牌库）。
    session: crate::session::SessionSlot,
    /// music.db 每进程一次（按 Profile cache 目录）。
    pool: OnceCell<SqlitePool>,
    cache_dir: PathBuf,
    /// M6-e：mpv 输出后端（设备枚举/选择；mpv 缺失=None=显式降级）。
    #[cfg(all(feature = "music", feature = "media"))]
    audio: Mutex<Option<MpvAudioOutput>>,
    /// M6-e：当前播放会话（单会话：新播放先 quit 旧会话；避开既有 session 槽名）。
    #[cfg(all(feature = "music", feature = "media"))]
    mpv_session: Mutex<Option<MpvMusicSession>>,
    /// M6-e：在播曲目 id（Stop 清空；会话存活即有播）。
    #[cfg(all(feature = "music", feature = "media"))]
    playing_id: Mutex<Option<String>>,
    /// M6-e：音频互斥插桩（意图登记+态迁移；跨域真裁决归 app/guard 层后续批）。
    #[cfg(all(feature = "music", feature = "media"))]
    guard: Mutex<AudioExclusiveGuard>,
    /// M6-e 小批：已加载歌词（活跃行索引的唯一真相=域 active_lrc_index）。
    #[cfg(all(feature = "music", feature = "media"))]
    lyrics: Mutex<Option<(Vec<hermitix_music::player::LrcLine>, i64)>>,
}

/// 组装 UI 音乐上下文（与 vision/media/learn 桥同一组装层范式）。
pub fn context(
    login_bridge: &crate::session::LoginBridge,
    profile: &Profile,
    store: Rc<RefCell<ConfigStore>>,
) -> MusicPageContext {
    let shared = Arc::new(BridgeShared {
        handle: login_bridge.runtime_handle(),
        session: login_bridge.session_handle(),
        pool: OnceCell::new(),
        cache_dir: profile.dir().join("cache").join("music"),
        #[cfg(all(feature = "music", feature = "media"))]
        audio: Mutex::new(Some(MpvAudioOutput::new())),
        #[cfg(all(feature = "music", feature = "media"))]
        mpv_session: Mutex::new(None),
        #[cfg(all(feature = "music", feature = "media"))]
        playing_id: Mutex::new(None),
        #[cfg(all(feature = "music", feature = "media"))]
        guard: Mutex::new(AudioExclusiveGuard::new()),
        #[cfg(all(feature = "music", feature = "media"))]
        lyrics: Mutex::new(None),
    });
    MusicPageContext {
        on_request: executor(Arc::clone(&shared), store),
    }
}

/// 请求执行器（注入 ui/music.rs）：GTK 线程只做配置快照与通道投递。
fn executor(shared: Arc<BridgeShared>, store: Rc<RefCell<ConfigStore>>) -> MusicRequestFn {
    Rc::new(
        move |request: MusicRequest, sender: async_channel::Sender<MusicEvent>| {
            // 服务端地址取当前配置快照；None=未配置，同步直接失败反馈。
            let Some(server_url) = store.borrow().config().server_url.clone() else {
                let _ = sender.send_blocking(MusicEvent::Failed {
                    request: request_label(&request).to_string(),
                    message: "未配置服务端地址（请先在设置页配置）".to_string(),
                });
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

/// 请求名人读标签（失败反馈 "{label}失败：{message}" 的 label 源）。
fn request_label(request: &MusicRequest) -> &'static str {
    match request {
        MusicRequest::Search { .. } => "搜索",
        MusicRequest::LoadFavorites => "收藏",
        MusicRequest::ToggleFavorite { .. } => "收藏开关",
        MusicRequest::BrowseArtists => "艺人",
        MusicRequest::BrowseAlbums { .. } => "专辑",
        MusicRequest::BrowseAlbumTracks { .. } => "专辑曲目",
        MusicRequest::LoadPlaylists => "歌单",
        MusicRequest::LoadPlaylistTracks { .. } => "歌单曲目",
        MusicRequest::CreatePlaylist { .. } => "新建歌单",
        MusicRequest::DeletePlaylist { .. } => "删除歌单",
        MusicRequest::AddPlaylistTrack { .. } => "加入歌单",
        MusicRequest::RemovePlaylistTrack { .. } => "移出歌单",
        MusicRequest::PlayTrack { .. } => "播放",
        MusicRequest::PausePlayback => "暂停",
        MusicRequest::ResumePlayback => "继续",
        MusicRequest::StopPlayback => "停止",
        MusicRequest::LoadLyrics { .. } => "歌词加载",
        MusicRequest::QueryPosition => "播放位置",
    }
}

/// 单请求编排（tokio 上下文）：会话快照 → 客户端构造 → 分支执行。
async fn handle_request(
    shared: &BridgeShared,
    server_url: &str,
    request: MusicRequest,
) -> Vec<MusicEvent> {
    let label = request_label(&request);
    let tokens = {
        let guard = shared.session.lock().await;
        guard.as_ref().map(|adapter| adapter.tokens())
    };
    let Some(tokens) = tokens else {
        return vec![failed(label, "未登录（请先登录后检索曲库）")];
    };
    let client = match MusicClient::connect_with_tokens(server_url, tokens).await {
        Ok(client) => client,
        Err(error) => return vec![failed(label, &format!("读取歌单曲目失败：{error}"))],
    };
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "music.db 初始化失败")];
    };
    match request {
        MusicRequest::Search { q } => search(&client, &pool, &q, label).await,
        MusicRequest::LoadFavorites => favorites(&client, &pool, label).await,
        MusicRequest::ToggleFavorite { id } => toggle_favorite(&client, &pool, &id, label).await,
        MusicRequest::BrowseArtists => match library::browse_artists(&client, &pool).await {
            Ok(rows) => vec![MusicEvent::ArtistsLoaded {
                items: rows
                    .iter()
                    .map(|row| ArtistItem {
                        id: row.id.clone(),
                        name: row.name.clone(),
                    })
                    .collect(),
            }],
            Err(error) => vec![failed(label, &error.user_message())],
        },
        MusicRequest::BrowseAlbums { artist_id } => {
            match library::browse_albums(&client, &pool, &artist_id).await {
                Ok(rows) => vec![MusicEvent::AlbumsLoaded {
                    items: rows
                        .iter()
                        .map(|row| AlbumItem {
                            id: row.id.clone(),
                            artist_id: row.artist_id.clone(),
                            name: row.name.clone(),
                        })
                        .collect(),
                }],
                Err(error) => vec![failed(label, &error.user_message())],
            }
        }
        MusicRequest::BrowseAlbumTracks { album_id } => {
            match library::browse_album_tracks(&client, &pool, &album_id).await {
                // 复用曲目列表呈现（q=专辑 id 作人读标签；空态由 search_empty_text 承接）。
                Ok(rows) => vec![MusicEvent::TracksLoaded {
                    q: format!("album:{album_id}"),
                    items: rows.iter().map(track_item).collect(),
                }],
                Err(error) => vec![failed(label, &error.user_message())],
            }
        }
        // —— M6-d 歌单批（域函数本地累积先行 + outbox 同事务；桥只编排+投影）——
        MusicRequest::LoadPlaylists => match playlist_user_id(&client).await {
            Ok(user_id) => {
                if let Err(error) = playlists::refresh_playlists(&client, &pool).await {
                    eprintln!(
                        "[music-bridge] playlists refresh skipped: {}",
                        error.user_message()
                    );
                }
                match playlists::list_playlists(&client, &pool, &user_id).await {
                    Ok(rows) => vec![MusicEvent::PlaylistsLoaded {
                        items: rows.iter().map(playlist_item).collect(),
                    }],
                    Err(error) => vec![failed(label, &error.user_message())],
                }
            }
            Err(message) => vec![failed(label, &message)],
        },
        MusicRequest::LoadPlaylistTracks { playlist_id } => {
            match playlist_user_id(&client).await {
                Ok(user_id) => {
                    match playlists::list_playlist_tracks(&pool, &user_id, &playlist_id).await {
                        Ok(rows) => {
                            // 读取端点 planned=本地累积态为唯一展示源（派工红线 2）；
                            // 行仅持 track_id——逐曲目按属主可见读口补齐呈现字段，
                            // 他人曲目镜像（None）跳过不越界（同收藏族口径）。
                            let mut items = Vec::new();
                            for row in &rows {
                                match db::tracks::get_track_visible(&pool, &user_id, &row.track_id)
                                    .await
                                {
                                    Ok(Some(track)) => items.push(track_item(&track)),
                                    Ok(None) => continue,
                                    Err(error) => {
                                        return vec![failed(
                                            label,
                                            &format!("读取歌单曲目失败：{error}"),
                                        )]
                                    }
                                }
                            }
                            vec![MusicEvent::PlaylistTracksLoaded { playlist_id, items }]
                        }
                        Err(error) => vec![failed(label, &error.user_message())],
                    }
                }
                Err(message) => vec![failed(label, &message)],
            }
        }
        MusicRequest::CreatePlaylist { name } => match playlist_user_id(&client).await {
            Ok(_) => match playlists::create_playlist(&client, &pool, &name).await {
                Ok(_) => vec![MusicEvent::PlaylistMutated {
                    op: "新建歌单".to_string(),
                }],
                Err(error) => vec![failed(label, &error.user_message())],
            },
            Err(message) => vec![failed(label, &message)],
        },
        MusicRequest::DeletePlaylist { id } => match playlist_user_id(&client).await {
            Ok(_) => match playlists::delete_playlist(&client, &pool, &id).await {
                Ok(()) => vec![MusicEvent::PlaylistMutated {
                    op: "删除歌单".to_string(),
                }],
                Err(error) => vec![failed(label, &error.user_message())],
            },
            Err(message) => vec![failed(label, &message)],
        },
        MusicRequest::AddPlaylistTrack {
            playlist_id,
            track_id,
        } => {
            match playlist_user_id(&client).await {
                Ok(_) => {
                    match playlists::add_playlist_track(&client, &pool, &playlist_id, &track_id)
                        .await
                    {
                        // D-MUS-03：重复入队允许（新增行各自占位）——结果照呈现不修正。
                        Ok(_) => vec![MusicEvent::PlaylistMutated {
                            op: "加入歌单".to_string(),
                        }],
                        Err(error) => vec![failed(label, &error.user_message())],
                    }
                }
                Err(message) => vec![failed(label, &message)],
            }
        }
        MusicRequest::RemovePlaylistTrack {
            playlist_id,
            track_id,
        } => {
            match playlist_user_id(&client).await {
                Ok(_) => {
                    match playlists::remove_playlist_track(&client, &pool, &playlist_id, &track_id)
                        .await
                    {
                        // D-MUS-03：一次删同曲目全部行（affected 行数如实透传）。
                        Ok(removed) => vec![MusicEvent::PlaylistMutated {
                            op: format!("移出歌单（{removed} 行）"),
                        }],
                        Err(error) => vec![failed(label, &error.user_message())],
                    }
                }
                Err(message) => vec![failed(label, &message)],
            }
        }
        // —— M6-e 播放传输（app 层 mpv 后端；mpv 缺失=显式降级，禁假播放）——
        #[cfg(all(feature = "music", feature = "media"))]
        MusicRequest::PlayTrack { id } => play_track(shared, &client, &id, label).await,
        #[cfg(all(feature = "music", feature = "media"))]
        MusicRequest::PausePlayback => {
            // 取出会话再 await（std MutexGuard 禁跨 await 持锁）。
            let mut taken = shared
                .mpv_session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            let events = match taken.as_mut() {
                Some(session) => {
                    session.set_paused(true).await;
                    vec![MusicEvent::PlaybackState {
                        playing: false,
                        track_id: shared_playing_track(shared),
                    }]
                }
                None => vec![failed(label, "无播放会话（先点选曲目播放）")],
            };
            if let Some(session) = taken {
                *shared.mpv_session.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
            }
            events
        }
        #[cfg(all(feature = "music", feature = "media"))]
        MusicRequest::ResumePlayback => {
            let mut taken = shared
                .mpv_session
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            let events = match taken.as_mut() {
                Some(session) => {
                    session.set_paused(false).await;
                    vec![MusicEvent::PlaybackState {
                        playing: true,
                        track_id: shared_playing_track(shared),
                    }]
                }
                None => vec![failed(label, "无播放会话（先点选曲目播放）")],
            };
            if let Some(session) = taken {
                *shared.mpv_session.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
            }
            events
        }
        #[cfg(all(feature = "music", feature = "media"))]
        MusicRequest::StopPlayback => {
            let mut guard = shared.mpv_session.lock().unwrap_or_else(|e| e.into_inner());
            let taken = guard.take();
            drop(guard);
            if let Some(mut session) = taken {
                session.quit();
            }
            *shared.playing_id.lock().unwrap_or_else(|e| e.into_inner()) = None;
            vec![MusicEvent::PlaybackState {
                playing: false,
                track_id: None,
            }]
        }
        #[cfg(all(feature = "music", feature = "media"))]
        MusicRequest::LoadLyrics { track_id } => {
            load_lyrics(shared, &client, &track_id, label).await
        }
        #[cfg(all(feature = "music", feature = "media"))]
        MusicRequest::QueryPosition => {
            let position_ms = {
                let guard = shared.mpv_session.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .as_ref()
                    .and_then(|session| session.position())
                    .map(|(secs, _)| (secs * 1000.0) as i64)
                    .unwrap_or(0)
            };
            let lyrics = shared
                .lyrics
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let active = lyrics.and_then(|(lines, offset_ms)| {
                hermitix_music::player::active_lrc_index(&lines, position_ms, offset_ms)
            });
            vec![MusicEvent::PlaybackTick {
                position_ms,
                active,
            }]
        }
        #[cfg(not(all(feature = "music", feature = "media")))]
        MusicRequest::PlayTrack { .. }
        | MusicRequest::PausePlayback
        | MusicRequest::ResumePlayback
        | MusicRequest::StopPlayback => vec![failed(label, "播放后端未随本渠道编译（显式降级）")],
    }
}

/// 歌单批共用的属主 id 解析（域层读口/写口的 per-user 键；失败=显式失败反馈）。
async fn playlist_user_id(client: &MusicClient) -> Result<String, String> {
    match library::current_user_id(client).await {
        Ok(user_id) => Ok(user_id),
        Err(error) => Err(error.user_message()),
    }
}

/// PlaylistRow → UI 投影（只透 id+name；属主/时间戳/shared/deleted 不上 UI，派工红线 4）。
fn playlist_item(
    row: &hermitix_music::db::playlists::PlaylistRow,
) -> hermitix_ui::music::PlaylistItem {
    hermitix_ui::music::PlaylistItem {
        id: row.id.clone(),
        name: row.name.clone(),
    }
}

/// 检索：镜像刷新（服务端滚动翻页）+ 本地读投影。刷新失败不阻断本地读
/// （离线兜底口径由域函数 eprintln 留痕；UI 只认结果）。
async fn search(
    client: &MusicClient,
    pool: &SqlitePool,
    q: &str,
    label: &'static str,
) -> Vec<MusicEvent> {
    let user_id = match library::current_user_id(client).await {
        Ok(user_id) => user_id,
        Err(error) => return vec![failed(label, &error.user_message())],
    };
    if let Err(error) = library::refresh_tracks_search(client, pool, q).await {
        eprintln!(
            "[music-bridge] tracks refresh skipped: {}",
            error.user_message()
        );
    }
    match library::search_local(pool, &user_id, q, SEARCH_LIMIT, 0).await {
        Ok(rows) => vec![MusicEvent::TracksLoaded {
            q: q.to_string(),
            items: rows.iter().map(track_item).collect(),
        }],
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// 收藏清单（域 list_favorites：best-effort 刷新 + 本地联查）。
async fn favorites(
    client: &MusicClient,
    pool: &SqlitePool,
    label: &'static str,
) -> Vec<MusicEvent> {
    match library::list_favorites(client, pool).await {
        Ok(views) => vec![MusicEvent::FavoritesLoaded {
            // 联查出 None=他人曲目镜像（D-MUS-01 不越界）——占位视图跳过不展示。
            items: views.iter().filter_map(favorite_item).collect(),
        }],
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// 收藏开关：域函数已内置本地累积先行——本桥只为 UI 决定加/减方向
/// （当前行收藏态由 UI 维护并在 FavoriteToggled 后收敛；桥侧以 favorites
/// 表事实为准：已收藏→remove，未收藏→add）。
async fn toggle_favorite(
    client: &MusicClient,
    pool: &SqlitePool,
    track_id: &str,
    label: &'static str,
) -> Vec<MusicEvent> {
    let user_id = match library::current_user_id(client).await {
        Ok(user_id) => user_id,
        Err(error) => return vec![failed(label, &error.user_message())],
    };
    let favorited = match db::favorites::is_favorite(pool, &user_id, track_id).await {
        Ok(flag) => flag,
        Err(error) => return vec![failed(label, &format!("读取收藏态失败：{error}"))],
    };
    let result = if favorited {
        playlists::remove_favorite(client, pool, track_id)
            .await
            .map(|_| ())
    } else {
        playlists::add_favorite(client, pool, track_id)
            .await
            .map(|_| ())
    };
    match result {
        Ok(()) => vec![MusicEvent::FavoriteToggled {
            id: track_id.to_string(),
            favorited: !favorited,
        }],
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// TrackRow → UI 投影（收藏态由收藏清单决定——本桥在填充后由 favorites
/// 读口校准：行投影仅透传缓存列，favorited 恒 false 由调用方按清单覆盖）。
fn track_item(row: &hermitix_music::db::tracks::TrackRow) -> TrackItem {
    TrackItem {
        id: row.id.clone(),
        title: row.title.clone(),
        artist_name: row.artist_name.clone(),
        album_name: row.album_name.clone(),
        duration_seconds: row.duration_seconds,
        format: row.format.clone(),
        favorited: false,
    }
}

/// FavoriteView → UI 投影（联查得到的曲目镜像；None=他人曲目不越界=跳过）。
fn favorite_item(view: &library::FavoriteView) -> Option<TrackItem> {
    let row = view.track.as_ref()?;
    Some(TrackItem {
        id: row.id.clone(),
        title: row.title.clone(),
        artist_name: row.artist_name.clone(),
        album_name: row.album_name.clone(),
        duration_seconds: row.duration_seconds,
        format: row.format.clone(),
        favorited: true,
    })
}

/// M6-e：在播曲目 id（无会话=None）。
#[cfg(all(feature = "music", feature = "media"))]
fn shared_playing_track(shared: &BridgeShared) -> Option<String> {
    shared
        .playing_id
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// M6-e：起播编排（stream_link→presign 直链→mpv 会话；单会话先 quit 旧）。
#[cfg(all(feature = "music", feature = "media"))]
async fn play_track(
    shared: &BridgeShared,
    client: &MusicClient,
    track_id: &str,
    label: &'static str,
) -> Vec<MusicEvent> {
    let Ok(_pool) = ensure_pool(shared).await else {
        return vec![failed(label, "music.db 初始化失败")];
    };
    let link = match hermitix_music::player::stream_link(client, track_id).await {
        Ok(link) => link,
        Err(error) => return vec![failed(label, &error.user_message())],
    };
    // 单会话：新播放先优雅退出旧会话（禁双 mpv 争音频）。
    {
        let mut guard = shared.mpv_session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut old) = guard.take() {
            old.quit();
        }
    }
    let device = shared
        .audio
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|audio| audio.selected_device().map(str::to_string));
    let session = match MpvMusicSession::spawn(&link.url, None, device.as_deref()).await {
        Ok(session) => session,
        Err(error) => return vec![failed(label, &format!("mpv 起播失败：{error}"))],
    };
    *shared.playing_id.lock().unwrap_or_else(|e| e.into_inner()) = Some(track_id.to_string());
    *shared.mpv_session.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
    // Guard 意图登记（请求期决策；后到者胜语义的跨域执行归后续 Guard 执行层批）。
    let mut events = Vec::new();
    let decision = shared
        .guard
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .request_exclusive();
    match decision {
        hermitix_music::player::GuardDecision::Granted => {}
        hermitix_music::player::GuardDecision::DegradedShared { reason } => {
            events.push(MusicEvent::GuardNotice {
                degraded: true,
                reason,
            });
        }
    }
    events.push(MusicEvent::PlaybackState {
        playing: true,
        track_id: Some(track_id.to_string()),
    });
    events
}

/// M6-e 小批：歌词加载（本地缓存读；无 LRC=显式 LyricsUnavailable，禁空转）。
#[cfg(all(feature = "music", feature = "media"))]
async fn load_lyrics(
    shared: &BridgeShared,
    client: &MusicClient,
    track_id: &str,
    label: &'static str,
) -> Vec<MusicEvent> {
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "music.db 初始化失败")];
    };
    match hermitix_music::player::load_lyrics_cached(&pool, track_id).await {
        Ok(Some(row)) => {
            let text = row.lrc_text.as_deref().unwrap_or("").trim();
            if text.is_empty() {
                *shared.lyrics.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return vec![MusicEvent::LyricsUnavailable {
                    track_id: track_id.to_string(),
                }];
            }
            let lines = hermitix_music::player::parse_lrc(text);
            if lines.is_empty() {
                *shared.lyrics.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return vec![MusicEvent::LyricsUnavailable {
                    track_id: track_id.to_string(),
                }];
            }
            let offset_ms = row.offset_ms.unwrap_or(0);
            *shared.lyrics.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((lines.clone(), offset_ms));
            vec![MusicEvent::LyricsLoaded {
                lines: lines
                    .iter()
                    .map(|line| hermitix_ui::music::LyricLine {
                        time_ms: line.time_ms,
                        text: line.text.clone(),
                    })
                    .collect(),
            }]
        }
        Ok(None) => vec![MusicEvent::LyricsUnavailable {
            track_id: track_id.to_string(),
        }],
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// music.db 每进程一次：建 cache 目录 → 直连文件（create_if_missing）→ 迁移。
async fn ensure_pool(shared: &BridgeShared) -> Result<SqlitePool, String> {
    shared
        .pool
        .get_or_try_init(|| async {
            tokio::fs::create_dir_all(&shared.cache_dir)
                .await
                .map_err(|error| format!("创建缓存目录失败：{error}"))?;
            let pool = db::connect_file(&shared.cache_dir.join("music.db"))
                .await
                .map_err(|error| format!("连接 music.db 失败：{error}"))?;
            db::run_migrations(&pool)
                .await
                .map_err(|error| format!("music.db 迁移失败：{error}"))?;
            Ok(pool)
        })
        .await
        .cloned()
}

fn failed(request: &str, message: &str) -> MusicEvent {
    MusicEvent::Failed {
        request: request.to_string(),
        message: message.to_string(),
    }
}
