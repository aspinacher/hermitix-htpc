// app reader tts (rule-22 split)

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
