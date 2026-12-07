// app reader converters (rule-22 split)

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
