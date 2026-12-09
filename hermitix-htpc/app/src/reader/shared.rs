// app reader shared state (rule-22 split)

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
    // ⑯轮 Q-P23：下载引擎改为 **app 层进程级单例**（app/src/download.rs）——
    // 本域不再自持（此前与 vision 各一份 = 两个队列，偏离方案「进程内单实例」）。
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
