//! 阅读桥（阅读/语音批 RT-4：app 侧阅读宿主组装）。
//!
//! 纪律（02 §5/R5，同 media 桥范式）：app 零业务逻辑——网络执行收敛在本桥借用
//! 的 tokio runtime（登录桥 worker 池）+ hermitix-book 域函数之上；
//! `hermitix_ui::reader` 只做页面呈现、输入归一与结果反馈，零网络直连。
//! 本模块零 GTK 直连（桥结构体全部 Send，跨 tokio 任务经 `Arc` 共享）。
//!
//! 打开链路（OpenBook 全链，B1 全域唯一下载）：
//! 会话令牌快照 → `BookClient::connect_with_tokens`（与登录会话共享令牌库，
//! net 401 单飞刷新同源生效，D-C-01 同款）→ `reader::read_link` presign JSON
//! → 格式守卫（DDL 闭集 pdf/epub，cbz 拒；本批渲染范围仅 EPUB，pdf 显式拒）
//! → `net::download::DownloadEngine`（Interactive 优先级）落盘
//! `<profile>/cache/book/{id}.epub` → 轮询终态 → `BookLocalStore::open_epub`
//! → `Loaded`。进度投影端口（`InMemoryProgressStore`）由桥持实例并经薄适配器
//! 注入门面：open_epub 读投影与 save_progress 写投影同源（meta.db §3.2 真
//! 实现后置注入点）。
//!
//! 配置权威源（D-RT-13/14）：font_scale/阅读四旋钮/朗读两旋钮一律以
//! ConfigStore 为权威（executor 在 GTK 线程每请求现读快照后移入 tokio，同
//! server_url 模式）——请求载荷携带的同名字段只是 UI 预览初值，桥侧覆盖。
//! 四旋钮/两旋钮稳态变更（Repaginate/TtsStart 收敛后）同步落盘
//! `ConfigStore::save_reader_prefs`/`save_tts_prefs`（GTK 线程同步写，同设置页
//! on_save 范式；同值跳过——防开书即把「未配置」写成显式缺省）。
//! user_id 为实时单元（`session::UserIdCell`，登录成功写/登出清）——构造期
//! 快照会永久 None 使书签 gate 结构性失效。
//!
//! 渠道门：`#[cfg(all(feature = "book", feature = "lobby"))]`（main.rs 挂载）——
//! 缺 book 域客户端或无 lobby 登录会话均显式回落 None（禁渠道外假功能；
//! standard 渠道无 book 特性，reader_context 恒 None，书籍页给未启用反馈）。

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::OnceCell;

use hermitix_core::config::{ConfigStore, ReaderPrefs, TtsPrefs};
use hermitix_core::profile::Profile;
use hermitix_net::download::{
    DownloadEngine, DownloadId, DownloadPriority, DownloadState, DownloadTask,
};
use hermitix_net::TokenStore;

use hermitix_book::client::{BookClient, BookError};
use hermitix_book::db;
use hermitix_book::db::bookmarks::BookmarkRow as DomainBookmarkRow;
use hermitix_book::epub::{self, EpubDoc};
use hermitix_book::local::BookLocalStore;
use hermitix_book::page::{
    self, BookLayout, PageView as DomainPageView, Viewport as DomainViewport, ANCHOR_CHARS,
};
use hermitix_book::reader::{
    self, InMemoryProgressStore, ProgressSnapshot, ReaderTheme, ReadingPosition,
    ReadingProgressStore, RenewDecision, Typography,
};
use hermitix_book::tts::{self, FollowAlong, SpeechOutput, TtsConfig as DomainTtsConfig, TtsState};

use hermitix_ui::reader::{
    reader_request_label, BookmarkRow, LoadedBook, PageView, ReaderEvent, ReaderPageContext,
    ReaderRequest, ReaderRequestFn, ReaderTtsState, ReadingPosition as UiPosition, TocRow,
    Typography as UiTypography, Viewport,
};

/// 开书下载轮询间隔/总时限（客户端基础设施常量，同 session.rs `LOGIN_TIMEOUT`
/// 定位——超时策略为基础设施策略而非业务配置；presign TTL 900s 是域常量
/// `reader::PRESIGN_TTL_FALLBACK_SECS`，下载等待取更宽上限）。
const OPEN_POLL_INTERVAL: Duration = Duration::from_millis(200);
const OPEN_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
/// 开书直链握手重取回合（T-BOO-02）：presign TTL 服务端可配，取链后经域
/// 判定（TTL 余量折减下限 `link_ttl_unusable` + 临期预刷
/// `renew_decision`==Refetch）筛出可用链；回合内重取封顶 2 次——超限显式
/// 失败（诚实失败，禁按 `PRESIGN_TTL_FALLBACK_SECS` 兜底假设硬下载）。
/// 客户端基础设施常量（同 OPEN_DOWNLOAD_TIMEOUT 定位，非业务阈值）。
const OPEN_LINK_ATTEMPTS: u32 = 2;
/// 跟读推进轮询 + 段最短发声保护窗（SAPI ASYNC 起播即返；段完成信号=
/// `SpeechOutput::is_speaking` 回落 false 轮询推进）。保护窗防「起播后
/// running state 尚未置位」被误判为段完成而跳段——v1 经验常量，登记待裁
/// P-TTS-01（真排版/音频时钟接入后降级）。
const TTS_POLL_INTERVAL: Duration = Duration::from_millis(150);
const TTS_MIN_SEGMENT_SPEAK: Duration = Duration::from_millis(400);

/// 跨 tokio 任务共享态（std Mutex 临界区极短且无 await 持锁——两个 SpeechOutput
/// 实现的 speak/stop/is_speaking 均为非阻塞收口：SAPI ASYNC 起播即返、
/// Silent 空转）。
struct BridgeShared {
    /// 登录桥 runtime 句柄（spawned 任务由 worker 驱动，不占 GTK 主线程）。
    handle: tokio::runtime::Handle,
    /// 会话槽克隆（每请求快照令牌库）。
    session: crate::session::SessionSlot,
    /// user_id 实时单元（登录桥持；书签属主键）。
    user_id: crate::session::UserIdCell,
    /// 下载引擎每进程一次（B1 全域唯一下载入口）。
    engine: OnceCell<Arc<DownloadEngine>>,
    /// book.db 每进程一次（按 Profile cache 目录；SQLite 全缓存 carve-out）。
    store: OnceCell<Arc<BookLocalStore>>,
    /// 阅读进度端口实例（门面注入与 save_progress 域函数共实例；meta.db §3.2
    /// 真实现后置注入点——替换本实例即可，零改调用点）。
    progress: Arc<InMemoryProgressStore>,
    cache_dir: PathBuf,
    /// 当前打开的书（doc + 已排 layout + 位置；Repaginate 锚点源）。
    book: Mutex<Option<OpenBookState>>,
    tts: Mutex<TtsSession>,
    /// 跟读轮询任务代号（起播/停止/退出递增；轮询任务自校삭基，禁鬼任务）。
    tts_generation: AtomicU64,
}

/// 当前书会话态（Repaginate 的锚点定位与位置保持源；layout None=首排未发生）。
#[derive(Clone)]
struct OpenBookState {
    book_id: String,
    doc: EpubDoc,
    layout: Option<BookLayout>,
    position: ReadingPosition,
}

/// 跟读会话（端口实例贯穿壳层生命周期；翻页/切书由 UI 重建 FollowAlong）。
struct TtsSession {
    /// 朗读后端（惰性构造）：Windows GDK 要求主线程 STA，而 SAPI 后端
    /// `CoInitializeEx(MTA)` 在 GTK 线程构造会致 `OleInitialize failed`
    /// 致命（RT-4 冒烟实测）。故 context() 不预构造，首播（TtsStart，必在
    /// tokio worker 线程——隐式 MTA）才经 `get_or_insert_with` 构造；
    /// None=尚未起播。构造点的字段级借用（`session.out.get_or_insert_with`）
    /// 与 follow/config 字段 disjoint，供共域调用（`&mut session.follow`）。
    out: Option<Box<dyn SpeechOutput>>,
    follow: FollowAlong,
    config: DomainTtsConfig,
    /// 高亮段号（Speaking 之外态时 UI 行高亮的保持源）。
    last_index: usize,
    /// 最近一次出声时刻（段最短发声保护窗判据）。
    spoken_at: Instant,
}

/// 每请求配置快照（ConfigStore 权威源：executor GTK 线程现读后移入 tokio）。
#[derive(Clone)]
struct RequestConfig {
    server_url: Option<String>,
    font_scale: f32,
    reader: Option<ReaderPrefs>,
    tts: Option<TtsPrefs>,
}

/// 组装 UI 阅读上下文（与 LoginBridge::login_context / media::context 同一组装
/// 层范式）。朗读后端在本函数定型（Windows→SAPI / 非 Windows→静音），贯穿壳层
/// 生命周期——main.rs 不再自持第二实例（cfg(all(book, not(lobby))) 才留）。
pub fn context(
    login_bridge: &crate::session::LoginBridge,
    profile: &Profile,
    store: Rc<RefCell<ConfigStore>>,
) -> ReaderPageContext {
    // 预览初值与跟读初态先落局部（RefCell 借用不跨语句存活到结构体字面量收尾，E0505）。
    let snapshot = store.borrow().config();
    let font_scale = snapshot.appearance.font_scale.value();
    // TtsSession 初值=落盘朗读配置（None=域缺省；首播前的 TtsResume 用之）。
    let initial_tts = tts_config_from_prefs(&snapshot.tts);
    drop(snapshot);
    let shared = Arc::new(BridgeShared {
        handle: login_bridge.runtime_handle(),
        session: login_bridge.session_handle(),
        user_id: login_bridge.user_id_handle(),
        engine: OnceCell::new(),
        store: OnceCell::new(),
        progress: Arc::new(InMemoryProgressStore::default()),
        cache_dir: profile.dir().join("cache"),
        book: Mutex::new(None),
        tts: Mutex::new(TtsSession {
            // 惰性构造（MTA/STA 冲突，见 TtsSession 文档）——None 至首播。
            out: None,
            follow: FollowAlong::from_page_text(""),
            config: initial_tts,
            last_index: 0,
            spoken_at: Instant::now(),
        }),
        tts_generation: AtomicU64::new(0),
    });
    ReaderPageContext {
        // UI 预览初值（真实生效值由 executor 每请求从 ConfigStore 现读，D-RT-13）。
        font_scale,
        user_id: login_bridge.user_id_handle(),
        on_exit: exit_fn(Arc::clone(&shared)),
        on_request: executor(shared, store),
    }
}

/// 退出沉浸（壳层 composed on_exit 的 app 段）：停跟读 + 代号递增使轮询任务
/// 自校삭基（stop 走端口统一收口，防退出后鬼音）。
fn exit_fn(shared: Arc<BridgeShared>) -> Rc<dyn Fn()> {
    Rc::new(move || {
        shared.tts_generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = shared.tts.lock() {
            // reborrow：MutexGuard Deref 后字段级分离借用（共域调用须先降 &mut）。
            let session = &mut *guard;
            if let Some(out) = session.out.as_deref() {
                tts::stop_follow(out, &mut session.follow);
            }
        }
    })
}

/// 请求执行器（注入 ui/reader.rs）：GTK 线程只做配置快照、稳态落盘与通道投递；
/// 网络/引擎/域调用全部 spawn 到 tokio（Send 闭包只持 Arc<BridgeShared>）。
fn executor(shared: Arc<BridgeShared>, store: Rc<RefCell<ConfigStore>>) -> ReaderRequestFn {
    Rc::new(
        move |request: ReaderRequest, sender: async_channel::Sender<ReaderEvent>| {
            // 稳态变更先落盘（同值跳过；**持久化先于快照**——快照须含本次调节值，
            // 使 ConfigStore 权威源（D-RT-13）与请求载荷口径一致；若先快照后落盘，
            // 旧值快照会覆盖用户本次调节）。
            match &request {
                ReaderRequest::Repaginate { typography, .. } => {
                    persist_reader_prefs(&store, typography);
                }
                ReaderRequest::TtsStart {
                    config: tts_config, ..
                } => persist_tts_prefs(&store, tts_config),
                _ => {}
            }
            // 配置快照（GTK 线程现读；请求载荷的同名字段被本快照覆盖，D-RT-13）。
            let config = store.borrow().config();
            let request_config = RequestConfig {
                server_url: config.server_url.clone(),
                font_scale: config.appearance.font_scale.value(),
                reader: config.reader.clone(),
                tts: config.tts.clone(),
            };
            let shared = Arc::clone(&shared);
            let handle = shared.handle.clone();
            handle.spawn(async move {
                for event in handle_request(&shared, &request_config, request, &sender).await {
                    let _ = sender.send(event).await;
                }
            });
        },
    )
}

/// 单请求编排（tokio 上下文）：会话快照 → 客户端构造 → 分支执行。
/// 本地态请求（Repaginate/书签/TTS）不构造客户端（开书后离线可续读）；
/// TTS 起播另起轮询任务（generation 守卫），经 sender 持续回传态变更。
async fn handle_request(
    shared: &Arc<BridgeShared>,
    config: &RequestConfig,
    request: ReaderRequest,
    sender: &async_channel::Sender<ReaderEvent>,
) -> Vec<ReaderEvent> {
    let label = reader_request_label(&request);
    match request {
        ReaderRequest::OpenBook { book_id } => {
            let (Some(server_url), Some(tokens)) =
                (config.server_url.clone(), session_tokens(shared).await)
            else {
                return vec![failed(&label, &missing_hint(config.server_url.is_none()))];
            };
            let client = match BookClient::connect_with_tokens(&server_url, tokens).await {
                Ok(client) => client,
                Err(error) => return vec![failed(&label, &error.user_message())],
            };
            open_book(shared, &client, &book_id, config).await
        }
        ReaderRequest::Repaginate {
            book_id,
            typography,
            font_scale: _,
            viewport,
        } => repaginate(shared, &book_id, &typography, config.font_scale, &viewport),
        ReaderRequest::SaveProgress {
            book_id,
            position,
            percent,
        } => {
            let (Some(server_url), Some(tokens)) =
                (config.server_url.clone(), session_tokens(shared).await)
            else {
                return vec![failed(&label, &missing_hint(config.server_url.is_none()))];
            };
            let client = match BookClient::connect_with_tokens(&server_url, tokens).await {
                Ok(client) => client,
                Err(error) => return vec![failed(&label, &error.user_message())],
            };
            save_progress(shared, &client, &book_id, &position, percent).await
        }
        ReaderRequest::AddBookmark { book_id, position } => {
            let Some(user) = user_snapshot(shared) else {
                return vec![failed(&label, "未登录（书签属主不可判定，请先登录）")];
            };
            let Ok(store) = ensure_store(shared).await else {
                return vec![failed(&label, "book.db 初始化失败")];
            };
            match store
                .add_bookmark(
                    &user,
                    &book_id,
                    reader::BOOKMARK_KIND_BOOKMARK,
                    Some(&position),
                    None,
                    None,
                )
                .await
            {
                Ok(_) => bookmark_events(shared, &store, &book_id, &label).await,
                Err(error) => vec![failed(&label, &error.user_message())],
            }
        }
        ReaderRequest::RemoveBookmark { id } => {
            let Some(user) = user_snapshot(shared) else {
                return vec![failed(&label, "未登录（书签属主不可判定，请先登录）")];
            };
            let Ok(store) = ensure_store(shared).await else {
                return vec![failed(&label, "book.db 初始化失败")];
            };
            match store.remove_bookmark(&user, &id).await {
                Ok(_) => {
                    // 列表重取按当前书（壳层同一时刻只开一书；未开书=空列表）。
                    let book_id = shared
                        .book
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|state| state.book_id.clone())
                        .unwrap_or_default();
                    bookmark_events(shared, &store, &book_id, &label).await
                }
                Err(error) => vec![failed(&label, &error.user_message())],
            }
        }
        ReaderRequest::TtsStart {
            page_text,
            config: ui_config,
        } => {
            // 权威源（D-RT-13）：ConfigStore 快照（executor 已先落盘，含本次
            // 调节值）；None=落盘失败或从未配置，回落请求载荷的 UI 初值。
            let authoritative = config.tts.as_ref().map(|prefs| {
                tts::normalize_config(DomainTtsConfig {
                    rate: prefs.rate,
                    volume: prefs.volume,
                })
            });
            tts_start(shared, &page_text, ui_config, sender, authoritative).await
        }
        ReaderRequest::TtsPause => {
            let mut guard = shared.tts.lock().unwrap();
            let session = &mut *guard;
            if let Some(out) = session.out.as_deref() {
                tts::pause_follow(out, &mut session.follow);
            }
            vec![tts_event(&session.follow, session.last_index)]
        }
        ReaderRequest::TtsResume => {
            let event = {
                let mut guard = shared.tts.lock().unwrap();
                let session = &mut *guard;
                // 惰性构造兜底（未起播即 Resume 的异常次序）：字段级借用分离——
                // out 与会话其余字段 disjoint，共域调用方可同时取。
                let out = session
                    .out
                    .get_or_insert_with(crate::speech::default_speech_output);
                match tts::resume_follow(&**out, &session.config, &mut session.follow) {
                    Ok(()) => {
                        session.spoken_at = Instant::now();
                        if let Some(index) = session.follow.highlight_index() {
                            session.last_index = index;
                        }
                        tts_event(&session.follow, session.last_index)
                    }
                    Err(error) => return vec![failed(&label, &error.user_message())],
                }
            };
            vec![event]
        }
        ReaderRequest::TtsStop => {
            // 代号递增：轮询任务自校삭基（stop 后禁推进）。
            shared.tts_generation.fetch_add(1, Ordering::SeqCst);
            let mut guard = shared.tts.lock().unwrap();
            let session = &mut *guard;
            if let Some(out) = session.out.as_deref() {
                tts::stop_follow(out, &mut session.follow);
            }
            vec![tts_event(&session.follow, session.last_index)]
        }
        ReaderRequest::TtsNext => tts_step(shared, &label, tts::next_segment).await,
        ReaderRequest::TtsPrev => tts_step(shared, &label, tts::prev_segment).await,
    }
}

// ====== OpenBook 全链（presign → download → open_epub → Loaded） ======

/// T-BOO-02 开书直链握手：提交下载前筛可用链。网络错误（read_link 失败）
/// 直接上抛（同 open_book 其它步骤口径，禁回合内空转烧重试）；仅「链本身
/// 不可用」（TTL 低于余量折减下限 / 临期进入预刷窗口）在回合内重取。
// clippy result_large_err：ReaderEvent 事件枚举含多域载荷（232B）——
// app↔ui 事件通道既定契约，禁为收窄 Err 改事件结构（反不兼容旧代码纪律）。
#[allow(clippy::result_large_err)]
async fn fetch_fresh_link(
    client: &BookClient,
    book_id: &str,
) -> Result<reader::ReadLink, ReaderEvent> {
    const LABEL: &str = "打开书籍";
    let mut last_hint = String::from("阅读直链不可用");
    for attempt in 1..=OPEN_LINK_ATTEMPTS {
        let link = match reader::read_link(client, book_id).await {
            Ok(link) => link,
            Err(error) => return Err(failed(LABEL, &error.user_message())),
        };
        let ttl_unusable = reader::link_ttl_unusable(&link);
        let stale = reader::renew_decision(&link, reader::now_epoch()) == RenewDecision::Refetch;
        if !ttl_unusable && !stale {
            return Ok(link);
        }
        let reason = if ttl_unusable {
            format!("TTL {}s 低于余量折减下限", link.expires_in_seconds)
        } else {
            String::from("直链临期（预刷窗口内）")
        };
        last_hint = format!("{reason}（重取 {attempt}/{OPEN_LINK_ATTEMPTS}）");
    }
    Err(failed(
        LABEL,
        &format!("{last_hint}：阅读直链暂不可用，请稍后重试"),
    ))
}

/// 下载等待（单任务）：Done → Ok；Failed/超时 → Err(message)。超时即取消
/// （防泄漏任务句柄）；Failed 为终态无需取消。原 open_book 内联轮询的同
/// 形态抽出——过期重取握手重提任务复用同一等待口径。
async fn wait_download(
    engine: &DownloadEngine,
    id: DownloadId,
    deadline: std::time::Instant,
) -> Result<(), String> {
    loop {
        match engine.status(id).await {
            Some(progress) => match progress.state {
                DownloadState::Done => return Ok(()),
                DownloadState::Failed(message) => return Err(format!("下载失败：{message}")),
                _ => {}
            },
            None => return Err(String::from("下载任务丢失（引擎状态异常）")),
        }
        if std::time::Instant::now() >= deadline {
            let _ = engine.cancel(id).await;
            return Err(String::from("下载超时（书籍较大或网络不佳，请重试）"));
        }
        tokio::time::sleep(OPEN_POLL_INTERVAL).await;
    }
}

async fn open_book(
    shared: &BridgeShared,
    client: &BookClient,
    book_id: &str,
    config: &RequestConfig,
) -> Vec<ReaderEvent> {
    const LABEL: &str = "打开书籍";
    let link = match fetch_fresh_link(client, book_id).await {
        Ok(link) => link,
        Err(event) => return vec![event],
    };
    // 格式守卫：DDL 闭集（cbz 拒）→ 本批渲染范围仅 EPUB（pdf 直开待裁，诚实失败）。
    let format = match reader::ensure_renderable(&link.format) {
        Ok(format) => format,
        Err(error) => return vec![failed(LABEL, &error.user_message())],
    };
    if !format.eq_ignore_ascii_case("epub") {
        return vec![failed(
            LABEL,
            &format!("当前版本仅支持 EPUB 阅读（检测到 {format}；PDF 直开待裁）"),
        )];
    }
    let Some(file_name) = cache_file_name(&link.book_id) else {
        return vec![failed(LABEL, "书籍 id 含非法路径字符")];
    };
    let Ok(engine) = ensure_engine(shared).await else {
        return vec![failed(LABEL, "下载引擎初始化失败")];
    };
    let Ok(store) = ensure_store(shared).await else {
        return vec![failed(LABEL, "book.db 初始化失败")];
    };
    let dest = shared.cache_dir.join("book").join(file_name);
    // Interactive 优先级：开书是交互等待（offline_read_task 的 Background 属预取）。
    let mut link = link;
    let mut id = engine
        .submit(DownloadTask::new(
            link.url.clone(),
            dest.clone(),
            DownloadPriority::Interactive,
        ))
        .await;
    let deadline = std::time::Instant::now() + OPEN_DOWNLOAD_TIMEOUT;
    let mut renewed = false;
    loop {
        match wait_download(&engine, id, deadline).await {
            Ok(()) => break,
            Err(message) => {
                // T-BOO-02 过期重取握手：下载失败若由直链临期/过期触发
                // （S3 presign 403/过期），重取新链按断点续传重提交一次
                // （同 dest → 引擎 .part/.part.meta 接续 + etag 一致性校验）；
                // 非临期失败原样透传（禁重取掩盖网络/服务端错误）。整链限
                // 一次重取（防过期震荡死循环）。
                if !renewed && reader::link_needs_renew(&link, reader::now_epoch()) {
                    let _ = engine.cancel(id).await;
                    match fetch_fresh_link(client, book_id).await {
                        Ok(fresh) => {
                            link = fresh;
                            id = engine
                                .submit(DownloadTask::new(
                                    link.url.clone(),
                                    dest.clone(),
                                    DownloadPriority::Interactive,
                                ))
                                .await;
                            renewed = true;
                            continue;
                        }
                        Err(event) => return vec![event],
                    }
                }
                return vec![failed(LABEL, &message)];
            }
        }
    }
    let bytes = match BookLocalStore::read_local_bytes(&dest) {
        Ok(bytes) => bytes,
        Err(error) => return vec![failed(LABEL, &error.user_message())],
    };
    let opened = match store.open_epub(&link.book_id, &bytes).await {
        Ok(opened) => opened,
        Err(error) => return vec![failed(LABEL, &error.user_message())],
    };
    let typography = typography_from_prefs(&config.reader);
    // 目标页：进度 position 自签串 "p{N}" 可解析则落该页（BOO-G03 不透明串，
    // 不可解析留首页——串本义不解析，只取 UI 自签约定）。
    let target_page = progress_target_page(&opened.progress.position);
    let position = ReadingPosition {
        book_id: opened.book_id.clone(),
        page: target_page,
        total_pages: None,
    };
    let bookmarks = match store.list_bookmarks(&opened.book_id).await {
        Ok(rows) => bookmark_rows(&rows),
        Err(error) => return vec![failed(LABEL, &error.user_message())],
    };
    // 存当前书（layout 待首排 Repaginate 回填；锚点源=本 position）。
    *shared.book.lock().unwrap() = Some(OpenBookState {
        book_id: opened.book_id.clone(),
        doc: opened.doc.clone(),
        layout: None,
        position: position.clone(),
    });
    vec![ReaderEvent::Loaded(LoadedBook {
        book_id: opened.book_id,
        title: opened.doc.title,
        author: (!opened.doc.author.trim().is_empty()).then(|| opened.doc.author.clone()),
        toc: toc_rows(&opened.doc.toc),
        // 首排未发生（视口未布局，不发明尺寸）：空表/空页，UI map 后补发
        // Repaginate → LayoutChanged 回填真页表（FM-BOO-12 位置保持）。
        chapter_starts: Vec::new(),
        pages: Vec::new(),
        position: ui_position(&position),
        typography: ui_typography(&typography),
        bookmarks,
    })]
}

// ====== Repaginate（FM-BOO-12 重排不丢阅读位置） ======

fn repaginate(
    shared: &BridgeShared,
    book_id: &str,
    typography: &UiTypography,
    font_scale: f32,
    viewport: &Viewport,
) -> Vec<ReaderEvent> {
    const LABEL: &str = "重排版面";
    let Some(state) = shared
        .book
        .lock()
        .unwrap()
        .clone()
        .filter(|state| state.book_id == book_id)
    else {
        return vec![failed(LABEL, "尚未打开书籍")];
    };
    let normalized = reader::normalize_typography(domain_typography(typography));
    let layout = BookLocalStore::paginate(
        &state.doc,
        &normalized,
        font_scale,
        &domain_viewport(viewport),
    );
    let total = layout.page_count() as i64;
    // 锚点定位：旧版式当前页文本前 ANCHOR_CHARS 字（域 locate_page 同长；
    // 锚失配由域函数回落章首页）。首排（无旧 layout）直接按页号钳入。
    let mut page = state.position.page.clamp(1, total.max(1));
    if let Some(old) = state.layout.as_ref() {
        let index = (state.position.page.max(1) as usize).saturating_sub(1);
        if let Some(old_page) = old.pages.get(index) {
            let anchor: String = old_page.text.chars().take(ANCHOR_CHARS).collect();
            let located = page::locate_page(&layout, old_page.chapter, &anchor) as i64 + 1;
            page = located.clamp(1, total.max(1));
        }
    }
    let position = ReadingPosition {
        book_id: book_id.to_string(),
        page,
        total_pages: Some(total),
    };
    *shared.book.lock().unwrap() = Some(OpenBookState {
        layout: Some(layout.clone()),
        position: position.clone(),
        ..state
    });
    vec![ReaderEvent::LayoutChanged {
        pages: page_views(&layout.pages),
        chapter_starts: layout.chapter_starts.clone(),
        position: ui_position(&position),
    }]
}

// ====== SaveProgress（PUT + 本地投影同端口） ======

async fn save_progress(
    shared: &BridgeShared,
    client: &BookClient,
    book_id: &str,
    position: &str,
    percent: i64,
) -> Vec<ReaderEvent> {
    const LABEL: &str = "保存进度";
    // 写投影端口：桥持实例经 deref coercion → &dyn ReadingProgressStore
    // （与 ensure_store 注入门面的 SharedProgress 同一实例，BOO-14 读写真实现）。
    match reader::save_progress(
        client,
        &*shared.progress,
        book_id,
        Some(position),
        Some(percent),
    )
    .await
    {
        Ok(_) => {
            // 桥内当前页同步（重排锚点源）：自签串可解析才动页号。
            let updated = {
                let mut guard = shared.book.lock().unwrap();
                guard
                    .as_mut()
                    .filter(|state| state.book_id == book_id)
                    .map(|state| {
                        if let Some(page) = hermitix_ui::reader::parse_page_position(position) {
                            state.position.page = page;
                        }
                        state.position.clone()
                    })
            };
            let position = updated.unwrap_or_else(|| ReadingPosition {
                book_id: book_id.to_string(),
                page: progress_target_page(position),
                total_pages: None,
            });
            vec![ReaderEvent::ProgressSaved {
                position: ui_position(&position),
            }]
        }
        Err(error) => vec![failed(LABEL, &error.user_message())],
    }
}

// ====== 书签本地累积（属主隔离由域门面保；本地读口重取） ======

async fn bookmark_events(
    _shared: &BridgeShared,
    store: &Arc<BookLocalStore>,
    book_id: &str,
    label: &str,
) -> Vec<ReaderEvent> {
    if book_id.is_empty() {
        return vec![ReaderEvent::BookmarksChanged {
            bookmarks: Vec::new(),
        }];
    }
    match store.list_bookmarks(book_id).await {
        Ok(rows) => vec![ReaderEvent::BookmarksChanged {
            bookmarks: bookmark_rows(&rows),
        }],
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

// ====== TTS 跟读编排（端口 + 状态机 + 轮询推进；BOO-14 播放非生成） ======

/// 起播：重建当前页跟读表 → 出声首段 → 回传初态 + 起轮询任务。
/// `authoritative`=ConfigStore 落盘朗读配置（D-RT-13 权威源；None 回落请求
/// 载荷的 UI 初值——仅落盘失败/首播未配置时出现）。
async fn tts_start(
    shared: &Arc<BridgeShared>,
    page_text: &str,
    config: hermitix_ui::reader::TtsConfig,
    sender: &async_channel::Sender<ReaderEvent>,
    authoritative: Option<DomainTtsConfig>,
) -> Vec<ReaderEvent> {
    const LABEL: &str = "开始朗读";
    let config = authoritative.unwrap_or_else(|| {
        tts::normalize_config(DomainTtsConfig {
            rate: config.rate,
            volume: config.volume,
        })
    });
    // 代号递增：旧轮询任务自校삭基（禁两个 poller 双推进）。
    let generation = shared.tts_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let outcome = {
        let mut guard = shared.tts.lock().unwrap();
        let session = &mut *guard;
        session.config = config.clone();
        session.follow = FollowAlong::from_page_text(page_text);
        // 惰性构造：首播必在 tokio worker 线程（隐式 MTA）——规避 GTK 主线程
        // STA 与 SAPI MTA 初始化冲突（见 TtsSession 文档）。
        let out = session
            .out
            .get_or_insert_with(crate::speech::default_speech_output);
        let started = tts::start_follow(&**out, &config, &mut session.follow);
        if started.is_ok() {
            if let Some(index) = session.follow.highlight_index() {
                session.last_index = index;
            }
            session.spoken_at = Instant::now();
        }
        started
    };
    match outcome {
        Ok(()) => {
            let initial = {
                let session = shared.tts.lock().unwrap();
                tts_event(&session.follow, session.last_index)
            };
            spawn_tts_poller(shared, generation, sender.clone());
            vec![initial]
        }
        Err(error) => vec![failed(LABEL, &error.user_message())],
    }
}

/// 媒体键步进（下一段/上一段）：域函数内含 advance/rewind + 出声/收尾。
async fn tts_step<F>(shared: &BridgeShared, label: &str, step: F) -> Vec<ReaderEvent>
where
    F: FnOnce(&dyn SpeechOutput, &DomainTtsConfig, &mut FollowAlong) -> Result<(), BookError>,
{
    let mut guard = shared.tts.lock().unwrap();
    let session = &mut *guard;
    // 惰性构造兜底（步进先于起播的异常次序）；字段级借用分离供共域调用。
    let out = session
        .out
        .get_or_insert_with(crate::speech::default_speech_output);
    match step(&**out, &session.config, &mut session.follow) {
        Ok(()) => {
            if let Some(index) = session.follow.highlight_index() {
                session.last_index = index;
            }
            if session.follow.state() == TtsState::Speaking {
                session.spoken_at = Instant::now();
            } else if session.follow.state() == TtsState::Finished {
                // 自然读到末段：停轮询（防 Finished 态空转 tick）。
                shared.tts_generation.fetch_add(1, Ordering::SeqCst);
            }
            vec![tts_event(&session.follow, session.last_index)]
        }
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// 轮询任务（generation 守卫）：段完成信号=is_speaking 回落且过最短发声窗 →
/// 域 `next_segment` 推进（内含出声/收尾 stop）→ 回传态变更。Finished/代号
/// 失效即退（禁鬼任务）。
fn spawn_tts_poller(
    shared: &Arc<BridgeShared>,
    generation: u64,
    sender: async_channel::Sender<ReaderEvent>,
) {
    // handle 先克隆再移入 Arc：spawn 借 shared.handle 的引用不得与 async move 捕获冲突。
    let handle = shared.handle.clone();
    let shared = Arc::clone(shared);
    handle.spawn(async move {
        let mut tick = tokio::time::interval(TTS_POLL_INTERVAL);
        loop {
            tick.tick().await;
            if shared.tts_generation.load(Ordering::SeqCst) != generation {
                break;
            }
            let event = {
                let mut guard = shared.tts.lock().unwrap();
                let session = &mut *guard;
                // None=尚未起播（tick 早于 TtsStart 或已停）：视作不发声。
                let speaking = session
                    .out
                    .as_ref()
                    .map(|out| out.is_speaking())
                    .unwrap_or(false);
                // finished 判据含 out.is_some()：Speaking 态仅由 start/resume
                // 置位（同临界区内已构造 out）——None 分支结构性不可达。
                let finished = session.follow.state() == TtsState::Speaking
                    && session.out.is_some()
                    && !speaking
                    && session.spoken_at.elapsed() >= TTS_MIN_SEGMENT_SPEAK;
                if !finished {
                    None
                } else if let Some(out) = session.out.as_deref() {
                    let result = tts::next_segment(out, &session.config, &mut session.follow);
                    if result.is_err() {
                        // 出声异常：统一停收口（禁半声鬼音）。
                        tts::stop_follow(out, &mut session.follow);
                    }
                    if let Some(index) = session.follow.highlight_index() {
                        session.last_index = index;
                    }
                    if session.follow.state() == TtsState::Speaking {
                        session.spoken_at = Instant::now();
                    }
                    Some(tts_event(&session.follow, session.last_index))
                } else {
                    None
                }
            };
            if let Some(event) = event {
                if sender.send(event).await.is_err() {
                    break; // 收件方（阅读器）已销毁
                }
                // Finished=本页跟读完成：自然收尾退出（用户翻页重建新会话）。
                if shared.tts.lock().unwrap().follow.state() == TtsState::Finished {
                    break;
                }
            }
        }
    });
}

/// 态变更事件（highlight_index 仅 Speaking 有值；其余态用 last_index 保持）。
fn tts_event(follow: &FollowAlong, index: usize) -> ReaderEvent {
    ReaderEvent::TtsStateChanged {
        state: map_tts_state(follow.state()),
        segment_index: index,
        segment_count: follow.segment_count(),
        current_segment: follow.current_segment().map(str::to_string),
    }
}

// ====== 初始化 helpers（OnceCell 每进程一次） ======

/// 下载引擎（0=不限速；`[network] bandwidth_limit_kbps` core 未解析域，归网络
/// 配置批——禁臆造限速值，0 为引擎中性语义）。
async fn ensure_engine(shared: &BridgeShared) -> Result<Arc<DownloadEngine>, String> {
    shared
        .engine
        .get_or_try_init(|| async {
            // DownloadEngine::new 同步构造（reqwest Client 内部共享池）。
            DownloadEngine::new(0)
                .map(Arc::new)
                .map_err(|error| format!("下载引擎初始化失败：{error}"))
        })
        .await
        .cloned()
}

/// book.db 每进程一次：建 cache/book 目录 → 直连文件（create_if_missing）→
/// 迁移 → 门面（进度端口注入桥持实例，open 读与 save 写同源）。
async fn ensure_store(shared: &BridgeShared) -> Result<Arc<BookLocalStore>, String> {
    shared
        .store
        .get_or_try_init(|| async {
            let dir = shared.cache_dir.join("book");
            tokio::fs::create_dir_all(&dir)
                .await
                .map_err(|error| format!("创建缓存目录失败：{error}"))?;
            let pool = db::connect_file(&dir.join("book.db"))
                .await
                .map_err(|error| format!("连接 book.db 失败：{error}"))?;
            db::run_migrations(&pool)
                .await
                .map_err(|error| format!("book.db 迁移失败：{error}"))?;
            Ok(Arc::new(BookLocalStore::with_progress_store(
                pool,
                Box::new(SharedProgress(Arc::clone(&shared.progress))),
            )))
        })
        .await
        .cloned()
}

/// 进度端口薄适配器（Arc<InMemoryProgressStore> → Box<dyn ReadingProgressStore>）。
struct SharedProgress(Arc<InMemoryProgressStore>);

impl ReadingProgressStore for SharedProgress {
    fn load(&self, book_id: &str) -> Option<ProgressSnapshot> {
        self.0.load(book_id)
    }

    fn save(&self, book_id: &str, position: &str, percent: i64) -> Result<(), String> {
        self.0.save(book_id, position, percent)
    }
}

/// 会话槽令牌快照（每次请求克隆 AuthAdapter 的令牌库；D-C-01 同款共享链）。
async fn session_tokens(shared: &BridgeShared) -> Option<Arc<TokenStore>> {
    let guard = shared.session.lock().await;
    guard.as_ref().map(|adapter| adapter.tokens())
}

/// user_id 实时单元快照（std Mutex 短临界区——UI crate 不引 tokio，锁型必须
/// 与 session::UserIdCell 同一实例兼容；禁持锁 await，本处无 await）。
fn user_snapshot(shared: &BridgeShared) -> Option<String> {
    shared.user_id.lock().unwrap().clone()
}

fn failed(request: &str, message: &str) -> ReaderEvent {
    ReaderEvent::Failed {
        request: request.to_string(),
        message: message.to_string(),
    }
}

/// 服务端地址/登录态缺失的人读提示（禁默认地址兜底、禁 401 空转）。
fn missing_hint(no_server: bool) -> String {
    if no_server {
        "未配置服务端地址（请先在设置页配置）".to_string()
    } else {
        "未登录（请先登录后打开书籍）".to_string()
    }
}

// ====== 纯函数（配置映射/路径/投影；单测覆盖） ======

/// 阅读四旋钮落盘（同值跳过：防开书即把「未配置」写成显式缺省；钳制单点在域
/// normalize_typography——本处再钳一次只作写盘前防御，值域单一事实源在域侧）。
fn persist_reader_prefs(store: &Rc<RefCell<ConfigStore>>, typography: &UiTypography) {
    let normalized = reader::normalize_typography(domain_typography(typography));
    let prefs = ReaderPrefs {
        font_size: normalized.font_size,
        line_height: normalized.line_height,
        margin_ratio: normalized.margin,
        theme: normalized.theme.as_str().to_string(),
    };
    if store.borrow().config().reader.as_ref() == Some(&prefs) {
        return;
    }
    if let Err(error) = store.borrow_mut().save_reader_prefs(prefs) {
        eprintln!("[book-reader] 阅读四旋钮落盘失败：{error}");
    }
}

/// 朗读两旋钮落盘（口径同 persist_reader_prefs：同值跳过 + 域侧钳制）。
fn persist_tts_prefs(store: &Rc<RefCell<ConfigStore>>, tts: &hermitix_ui::reader::TtsConfig) {
    let normalized = tts::normalize_config(DomainTtsConfig {
        rate: tts.rate,
        volume: tts.volume,
    });
    let prefs = TtsPrefs {
        rate: normalized.rate,
        volume: normalized.volume,
    };
    if store.borrow().config().tts.as_ref() == Some(&prefs) {
        return;
    }
    if let Err(error) = store.borrow_mut().save_tts_prefs(prefs) {
        eprintln!("[book-reader] 朗读两旋钮落盘失败：{error}");
    }
}

/// 配置 `[book]` 段 → 域排版（None=未配置，回落域缺省；反硬编码：本层不复制
/// 第二份缺省值）。主题闭集合法性归域 `ReaderTheme::parse`。
fn typography_from_prefs(prefs: &Option<ReaderPrefs>) -> Typography {
    match prefs {
        Some(prefs) => {
            let theme = ReaderTheme::parse(&prefs.theme).unwrap_or_else(|| {
                eprintln!(
                    "[book-reader] 阅读主题 {:?} 不在域闭集（light/dark/sepia），回落域缺省主题",
                    prefs.theme
                );
                Typography::default().theme
            });
            reader::normalize_typography(Typography {
                font_size: prefs.font_size,
                line_height: prefs.line_height,
                margin: prefs.margin_ratio,
                theme,
            })
        }
        None => Typography::default(),
    }
}

/// 配置 `[tts]` 段 → 域朗读配置（None=未配置回落域缺省；钳制归域）。
fn tts_config_from_prefs(prefs: &Option<TtsPrefs>) -> DomainTtsConfig {
    match prefs {
        Some(prefs) => tts::normalize_config(DomainTtsConfig {
            rate: prefs.rate,
            volume: prefs.volume,
        }),
        None => DomainTtsConfig::default(),
    }
}

/// 进度 position 自签串 "p{N}" → 目标页（BOO-G03 不透明串不透语义；只取 UI
/// 自签约定 `hermitix_ui::reader::parse_page_position`，不可解析留首页）。
fn progress_target_page(position: &str) -> i64 {
    hermitix_ui::reader::parse_page_position(position).unwrap_or(1)
}

/// 缓存文件名（落盘键）：服务端 id trim + `.epub`；含路径分隔/`..`/NUL 拒
/// （防越界写；服务端 id 为 UUID 形态）。
fn cache_file_name(book_id: &str) -> Option<String> {
    let trimmed = book_id.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return None;
    }
    Some(format!("{trimmed}.epub"))
}

fn domain_theme(theme: hermitix_ui::reader::ReaderTheme) -> ReaderTheme {
    use hermitix_ui::reader::ReaderTheme as Ui;
    match theme {
        Ui::Light => ReaderTheme::Light,
        Ui::Dark => ReaderTheme::Dark,
        Ui::Sepia => ReaderTheme::Sepia,
    }
}

fn ui_theme(theme: ReaderTheme) -> hermitix_ui::reader::ReaderTheme {
    use hermitix_ui::reader::ReaderTheme as Ui;
    match theme {
        ReaderTheme::Light => Ui::Light,
        ReaderTheme::Dark => Ui::Dark,
        ReaderTheme::Sepia => Ui::Sepia,
    }
}

fn domain_typography(t: &UiTypography) -> Typography {
    Typography {
        font_size: t.font_size,
        line_height: t.line_height,
        margin: t.margin,
        theme: domain_theme(t.theme),
    }
}

fn ui_typography(t: &Typography) -> UiTypography {
    UiTypography {
        font_size: t.font_size,
        line_height: t.line_height,
        margin: t.margin,
        theme: ui_theme(t.theme),
    }
}

fn domain_viewport(v: &Viewport) -> DomainViewport {
    DomainViewport {
        width_px: v.width_px,
        height_px: v.height_px,
    }
}

fn ui_position(p: &ReadingPosition) -> UiPosition {
    UiPosition {
        book_id: p.book_id.clone(),
        page: p.page,
        total_pages: p.total_pages,
    }
}

fn page_views(pages: &[DomainPageView]) -> Vec<PageView> {
    pages
        .iter()
        .map(|page| PageView {
            chapter: page.chapter,
            text: page.text.clone(),
        })
        .collect()
}

fn toc_rows(entries: &[epub::TocEntry]) -> Vec<TocRow> {
    entries
        .iter()
        .map(|entry| TocRow {
            label: entry.label.clone(),
            chapter: entry.chapter,
        })
        .collect()
}

/// 域书签行 → UI 镜像（user_id/deleted_at/created_at 属服务端/仓储态，
/// UI 不呈现；updated_at 原串透传）。
fn bookmark_rows(rows: &[DomainBookmarkRow]) -> Vec<BookmarkRow> {
    rows.iter()
        .map(|row| BookmarkRow {
            id: row.id.clone(),
            book_id: row.book_id.clone(),
            kind: row.kind.clone(),
            position: row.position.clone(),
            note: row.note.clone(),
            color: row.color.clone(),
            updated_at: row.updated_at.clone(),
        })
        .collect()
}

/// 域跟读态 → UI 镜像态（两枚举同构；值单一事实源在域 tts.rs）。
fn map_tts_state(state: TtsState) -> ReaderTtsState {
    match state {
        TtsState::Idle => ReaderTtsState::Idle,
        TtsState::Speaking => ReaderTtsState::Speaking,
        TtsState::Paused => ReaderTtsState::Paused,
        TtsState::Finished => ReaderTtsState::Finished,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui_typography_fixture() -> UiTypography {
        UiTypography {
            font_size: 24.0,
            line_height: 1.5,
            margin: 0.2,
            theme: hermitix_ui::reader::ReaderTheme::Dark,
        }
    }

    /// 进度自签串解析：p42→42；空串/CFI/越界值留首页（禁假页码）。
    #[test]
    fn progress_target_page_parses_self_signed_token_only() {
        assert_eq!(progress_target_page("p42"), 42);
        assert_eq!(progress_target_page(" p7 "), 7);
        assert_eq!(progress_target_page(""), 1);
        assert_eq!(
            progress_target_page("epubcfi(/2/4/10)"),
            1,
            "不透明串不透解析"
        );
        assert_eq!(progress_target_page("p0"), 1, "页号 1 基");
        assert_eq!(progress_target_page("p-3"), 1);
    }

    /// 缓存文件名：trim + .epub；路径分隔/.. 拒（防越界写）。
    #[test]
    fn cache_file_name_rejects_traversal() {
        assert_eq!(cache_file_name(" b1 ").as_deref(), Some("b1.epub"));
        assert_eq!(cache_file_name("b-1").as_deref(), Some("b-1.epub"));
        assert_eq!(cache_file_name("../escape"), None);
        assert_eq!(cache_file_name("a/b"), None);
        assert_eq!(cache_file_name("a\\b"), None);
        assert_eq!(cache_file_name(".."), None);
        assert_eq!(cache_file_name("   "), None);
    }

    /// 配置 → 域排版：None=域缺省（16/1.6/0.1/sepia）；越界钳制；未知主题回落。
    #[test]
    fn typography_from_prefs_maps_clamps_and_falls_back() {
        let default = typography_from_prefs(&None);
        assert_eq!(
            (default.font_size, default.line_height, default.margin),
            (16.0, 1.6, 0.1)
        );
        assert_eq!(default.theme, ReaderTheme::Sepia, "域缺省主题");
        let configured = typography_from_prefs(&Some(ReaderPrefs {
            font_size: 99.0,
            line_height: 0.1,
            margin_ratio: 9.0,
            theme: "DARK".to_string(),
        }));
        assert_eq!(
            (
                configured.font_size,
                configured.line_height,
                configured.margin
            ),
            (32.0, 1.2, 0.25),
            "钳制单点在域 normalize"
        );
        assert_eq!(configured.theme, ReaderTheme::Dark, "大小写归一");
        let unknown = typography_from_prefs(&Some(ReaderPrefs {
            font_size: 16.0,
            line_height: 1.6,
            margin_ratio: 0.1,
            theme: "midnight".to_string(),
        }));
        assert_eq!(unknown.theme, ReaderTheme::Sepia, "未知主题回落域缺省主题");
    }

    /// 配置 → 域朗读：None=域缺省（1.0/0.8）；越界钳制。
    #[test]
    fn tts_config_from_prefs_maps_and_clamps() {
        let default = tts_config_from_prefs(&None);
        assert_eq!((default.rate, default.volume), (1.0, 0.8));
        let configured = tts_config_from_prefs(&Some(TtsPrefs {
            rate: 0.1,
            volume: 5.0,
        }));
        assert_eq!((configured.rate, configured.volume), (0.5, 1.0));
    }

    /// UI 镜像 → 域形态 round-trip（字段无丢失；theme 双向同值）。
    #[test]
    fn typography_and_position_mirror_round_trip() {
        let ui = ui_typography_fixture();
        let domain = domain_typography(&ui);
        assert_eq!(ui_typography(&domain), ui);
        let position = ReadingPosition {
            book_id: "b1".into(),
            page: 7,
            total_pages: Some(120),
        };
        assert_eq!(ui_position(&position).page, 7);
        assert_eq!(
            domain_viewport(&Viewport {
                width_px: 800.0,
                height_px: 600.0
            }),
            DomainViewport {
                width_px: 800.0,
                height_px: 600.0
            }
        );
    }

    /// 书签行投影：六列透传；仓储/服务端态列（user_id/deleted_at/created_at）不出镜。
    #[test]
    fn bookmark_rows_projects_ui_columns_only() {
        let domain = DomainBookmarkRow {
            id: "m1".into(),
            user_id: "u1".into(),
            book_id: "b1".into(),
            kind: "bookmark".into(),
            position: Some("p12".into()),
            note: None,
            color: None,
            deleted_at: None,
            created_at: Some("2026-12-01T00:00:00Z".into()),
            updated_at: Some("2026-12-02T00:00:00Z".into()),
        };
        let rows = bookmark_rows(std::slice::from_ref(&domain));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "m1");
        assert_eq!(rows[0].position.as_deref(), Some("p12"));
        assert_eq!(rows[0].updated_at.as_deref(), Some("2026-12-02T00:00:00Z"));
        assert_eq!(rows[0].kind, "bookmark");
    }

    /// 跟读态映射：四臂同构（值源在域 tts.rs）。
    #[test]
    fn map_tts_state_covers_all_variants() {
        use TtsState as D;
        assert!(matches!(
            (map_tts_state(D::Idle), map_tts_state(D::Finished)),
            (ReaderTtsState::Idle, ReaderTtsState::Finished)
        ));
        assert_eq!(map_tts_state(D::Speaking), ReaderTtsState::Speaking);
        assert_eq!(map_tts_state(D::Paused), ReaderTtsState::Paused);
    }

    /// 缺失提示：未配置地址 vs 未登录（两条不同人读文案）。
    #[test]
    fn missing_hint_distinguishes_server_and_session() {
        assert!(missing_hint(true).contains("未配置服务端地址"));
        assert!(missing_hint(false).contains("未登录"));
    }

    /// 失败事件句式与 UI reader_feedback 同源（"{label}失败：{message}" 的载荷半）。
    #[test]
    fn failed_event_carries_label_and_message() {
        let event = failed("打开书籍", "书不存在");
        match event {
            ReaderEvent::Failed { request, message } => {
                assert_eq!(request, "打开书籍");
                assert_eq!(message, "书不存在");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }
}
