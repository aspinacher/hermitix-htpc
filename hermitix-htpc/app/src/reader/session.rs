// app reader session chain (rule-22 split)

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

/// T-BOO-02 开书直链握手：提交下载前筛可用链。网络错误（read_link 失败）
/// 直接上抛（同 open_book 其它步骤口径，禁回合内空转烧重试）；仅「链本身
/// 不可用」（TTL 低于余量折减下限 / 临期进入预刷窗口）在回合内重取。
/// （2026-12-09 归位：此注释原在 reader/bridge.rs 末尾悬空未接住条目，
/// 致 rustfmt 无法解析该模块；按「研发阶段错误实现直接重构」移至本函数上方。）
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
