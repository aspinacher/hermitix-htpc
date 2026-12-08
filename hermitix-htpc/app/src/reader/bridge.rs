// app reader bridge entry (rule-22 split)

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
//
// 2026-12-09：本文件末尾原有两段**孤儿注释**（T-BOO-02 开书直链握手说明 +
// clippy result_large_err 说明）在 ae0ee78 拆分时被留在此处且未接住任何条目，
// rustfmt 报 "expected item after doc comment" 且无法解析本模块。
// 处理：T-BOO-02 注释**归位**到 reader/session.rs 的 open_book 函数上方；
// clippy 说明归位到 reader/shared.rs 的 ReaderEvent 定义处。禁留孤儿注释。
