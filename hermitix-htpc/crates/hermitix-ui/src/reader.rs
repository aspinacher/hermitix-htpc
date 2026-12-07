//! reader.reader (RT-01..14). Rule-22 split 2026-12-07, mother keeps pointer and tests.
//! - reader/types.rs: constants/theme/typography/DTO/request-event/pure fns/ReaderPage struct;
//! - reader/build.rs: build widget tree; reader/page.rs: wiring and event handling;
//! - reader/render.rs: rendering; reader/smoke.rs: smoke hooks; reader/widgets.rs: builders.

#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::gdk;
#[allow(unused_imports)]
use gtk4::glib;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use gtk4::{
    Adjustment, Align, Box as GtkBox, Button, Label, ListBox, ListBoxRow, Orientation, Overlay,
    ProgressBar, ScrolledWindow, SpinButton,
};
#[allow(unused_imports)]
use std::cell::{Cell, RefCell};
#[allow(unused_imports)]
use std::rc::Rc;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};

pub mod types;
pub use types::*;
mod build;
mod page;
mod render;
pub mod smoke;
mod widgets;
mod wire;

// ====== 纯函数单测（镜像族双跑：判据与 hermitix-book 同源） ======

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(page: i64, total: Option<i64>) -> ReadingPosition {
        ReadingPosition {
            book_id: "b1".into(),
            page,
            total_pages: total,
        }
    }

    fn sample_bookmark(kind: &str, position: Option<&str>, note: Option<&str>) -> BookmarkRow {
        BookmarkRow {
            id: "m1".into(),
            book_id: "b1".into(),
            kind: kind.into(),
            position: position.map(str::to_string),
            note: note.map(str::to_string),
            color: None,
            updated_at: None,
        }
    }

    // ====== user_id cell 族（RT-4 D-RT-14） ======

    #[test]
    fn current_user_id_reflects_live_cell_writes() {
        let cell: UserIdCell = Arc::new(Mutex::new(None));
        // 未登录 gate：None → 书签禁用态（原 is_none() 快照语义）
        assert_eq!(current_user_id(&cell), None);
        // 登录成功写（session 桥 login_via_server 路径同形态）
        *cell.lock().unwrap() = Some("u-42".to_string());
        assert_eq!(current_user_id(&cell).as_deref(), Some("u-42"));
        // 登出清空 → gate 回落
        *cell.lock().unwrap() = None;
        assert_eq!(current_user_id(&cell), None);
    }

    // ====== 主题闭集族 ======

    #[test]
    fn reader_theme_closed_set_labels_and_parse() {
        // 闭集序 + 中文标签 + 机器值（持久化/请求载荷同 as_str）。
        assert_eq!(ReaderTheme::ALL.len(), 3);
        assert_eq!(ReaderTheme::Light.label(), "浅色");
        assert_eq!(ReaderTheme::Dark.label(), "深色");
        assert_eq!(ReaderTheme::Sepia.label(), "护眼");
        assert_eq!(ReaderTheme::Light.as_str(), "light");
        assert_eq!(ReaderTheme::Dark.as_str(), "dark");
        assert_eq!(ReaderTheme::Sepia.as_str(), "sepia");
        // 解析：大小写/空白归一；未知 → None（禁兜底默认假值）。
        assert_eq!(ReaderTheme::parse("DARK"), Some(ReaderTheme::Dark));
        assert_eq!(ReaderTheme::parse(" Sepia "), Some(ReaderTheme::Sepia));
        assert_eq!(ReaderTheme::parse("blue"), None);
        assert_eq!(ReaderTheme::parse(""), None);
        // 枚举缺省=Light（域 #[default] 同）；Sepia 是 Typography 缺省主题，
        // 二者不同物（D-RT-01 镜像纪律：判据逐项对齐，不混谈）。
        assert_eq!(ReaderTheme::default(), ReaderTheme::Light);
    }

    // ====== 排版四旋钮族 ======

    #[test]
    fn typography_default_matches_domain() {
        let d = Typography::default();
        assert_eq!(
            (d.font_size, d.line_height, d.margin, d.theme),
            (16.0, 1.6, 0.1, ReaderTheme::Sepia),
            "缺省与 config.example.toml [book] 同源（D-RT-01 镜像）"
        );
        // 钳制区间钉死（05 §368 四旋钮）。
        assert_eq!(
            (
                FONT_SIZE_MIN,
                FONT_SIZE_MAX,
                LINE_HEIGHT_MIN,
                LINE_HEIGHT_MAX,
                MARGIN_MIN,
                MARGIN_MAX,
            ),
            (12.0, 32.0, 1.2, 2.0, 0.0, 0.25)
        );
    }

    #[test]
    fn normalize_typography_clamps_and_falls_back() {
        let clamped = normalize_typography(Typography {
            font_size: 99.0,
            line_height: 0.1,
            margin: 9.0,
            theme: ReaderTheme::Light,
        });
        assert_eq!(
            (clamped.font_size, clamped.line_height, clamped.margin),
            (32.0, 1.2, 0.25),
            "越界夹区间"
        );
        assert_eq!(
            clamped.theme,
            ReaderTheme::Light,
            "theme 不在 normalize 范围"
        );
        let nan = normalize_typography(Typography {
            font_size: f32::NAN,
            line_height: f32::INFINITY,
            margin: f32::NAN,
            theme: ReaderTheme::Dark,
        });
        assert_eq!(
            (nan.font_size, nan.line_height, nan.margin),
            (16.0, 1.6, 0.1),
            "非有限回落缺省"
        );
    }

    #[test]
    fn effective_font_size_clamps_product() {
        let d = Typography::default();
        // 05 §143：clamp(字号 × font_scale, 12, 32)。
        assert_eq!(effective_font_size(&d, 1.0), 16.0);
        assert_eq!(effective_font_size(&d, 1.5), 24.0);
        assert_eq!(
            effective_font_size(
                &Typography {
                    font_size: 40.0,
                    ..d
                },
                2.0
            ),
            32.0,
            "40×2 钳上界"
        );
        assert_eq!(
            effective_font_size(
                &Typography {
                    font_size: 4.0,
                    ..d
                },
                0.9
            ),
            12.0,
            "极小×压低守住下界 12"
        );
        // 非正/非有限 scale 按 1.0。
        assert_eq!(effective_font_size(&d, 0.0), 16.0);
        assert_eq!(effective_font_size(&d, -2.0), 16.0);
        assert_eq!(effective_font_size(&d, f32::NAN), 16.0);
    }

    #[test]
    fn is_large_text_threshold_at_18px() {
        assert!(!is_large_text(17.9), "低于阈值不算大字");
        assert!(is_large_text(18.0), "18px 即阈值");
        assert!(is_large_text(24.0));
        assert!(!is_large_text(12.0));
    }

    // ====== 翻页/进度族（域 turn_page/page_percent/can_turn 镜像） ======

    #[test]
    fn can_turn_boundary_silence() {
        assert!(!can_turn(&pos(1, Some(10)), PageTurn::Prev), "首页不前翻");
        assert!(can_turn(&pos(2, Some(10)), PageTurn::Prev));
        assert!(can_turn(&pos(1, Some(10)), PageTurn::Next));
        assert!(!can_turn(&pos(10, Some(10)), PageTurn::Next), "末页不后翻");
        assert!(!can_turn(&pos(3, None), PageTurn::Next), "总页未知保守不翻");
        assert!(
            !can_turn(&pos(1, Some(0)), PageTurn::Next),
            "total=0 空书保守不翻"
        );
    }

    #[test]
    fn turn_page_mirrors_domain_saturating() {
        assert_eq!(turn_page(&pos(1, Some(10)), PageTurn::Prev).page, 1);
        assert_eq!(turn_page(&pos(1, Some(10)), PageTurn::Next).page, 2);
        assert_eq!(turn_page(&pos(10, Some(10)), PageTurn::Next).page, 10);
        assert_eq!(turn_page(&pos(10, Some(10)), PageTurn::Prev).page, 9);
        assert_eq!(
            turn_page(&pos(3, None), PageTurn::Next).page,
            4,
            "总页未知不钳上界"
        );
        // 极端页号饱和（本地态损坏的防御口径）。
        assert_eq!(turn_page(&pos(i64::MIN, None), PageTurn::Prev).page, 1);
        assert_eq!(
            turn_page(&pos(i64::MIN, None), PageTurn::Next).page,
            i64::MIN + 1
        );
        assert_eq!(
            turn_page(&pos(i64::MAX, None), PageTurn::Next).page,
            i64::MAX
        );
        assert_eq!(
            turn_page(&pos(i64::MAX, None), PageTurn::Prev).page,
            i64::MAX - 1
        );
        // 恒推进语义不随 total 0 变化。
        assert_eq!(turn_page(&pos(1, Some(0)), PageTurn::Next).page, 2);
    }

    #[test]
    fn page_percent_derives_without_overflow() {
        assert_eq!(page_percent(&pos(3, Some(10))), 30);
        assert_eq!(page_percent(&pos(10, Some(10))), 100, "末页=100%");
        assert_eq!(page_percent(&pos(3, None)), 0, "total 缺失兜底 0");
        assert_eq!(page_percent(&pos(0, Some(10))), 0, "page 0 兜底 0");
        assert_eq!(
            page_percent(&pos(5, Some(0))),
            0,
            "total 0 兜底 0（禁除零）"
        );
        // 大页数不溢出（i128 中间计算；i64 直乘会在 debug 下 panic）。
        assert_eq!(page_percent(&pos(i64::MAX / 2, Some(i64::MAX / 2))), 100);
        assert_eq!(page_percent(&pos(i64::MAX, Some(i64::MAX))), 100);
        assert_eq!(
            page_percent(&pos(100, Some(10))),
            100,
            "page 超 total 先钳制"
        );
        assert_eq!(
            page_percent(&pos(5, Some(-3))),
            0,
            "total 非正（含负）兜底 0"
        );
    }

    // ====== 边缘/夜间/章页族 ======

    #[test]
    fn edge_action_three_zones_and_nan_safe() {
        assert_eq!(edge_action(0.0), EdgeAction::Prev);
        assert_eq!(edge_action(0.24), EdgeAction::Prev, "左 1/4=翻上页");
        assert_eq!(edge_action(0.26), EdgeAction::Center, "中段=工具栏");
        assert_eq!(edge_action(0.74), EdgeAction::Center);
        assert_eq!(edge_action(0.75), EdgeAction::Next, "右 1/4=翻下页");
        assert_eq!(edge_action(1.0), EdgeAction::Next);
        // NaN 比较假 → Center（禁翻页误触）；非有限（inf）同走 Center 保守态。
        assert_eq!(edge_action(f32::NAN), EdgeAction::Center);
        assert_eq!(
            edge_action(f32::INFINITY),
            EdgeAction::Center,
            "右外延非有限保守中段"
        );
        assert_eq!(
            edge_action(f32::NEG_INFINITY),
            EdgeAction::Center,
            "左外延非有限保守中段"
        );
    }

    #[test]
    fn night_toggle_dark_and_day_states() {
        assert_eq!(night_toggle(ReaderTheme::Light), ReaderTheme::Dark);
        assert_eq!(night_toggle(ReaderTheme::Sepia), ReaderTheme::Dark);
        assert_eq!(night_toggle(ReaderTheme::Dark), ReaderTheme::Sepia);
        // 幂等可逆：两次切换回原态（Dark 走 Sepia 桥）。
        let start = ReaderTheme::Light;
        assert_eq!(night_toggle(night_toggle(start)), ReaderTheme::Sepia);
        assert_eq!(
            night_toggle(night_toggle(ReaderTheme::Sepia)),
            ReaderTheme::Sepia
        );
        assert_eq!(
            night_toggle(night_toggle(ReaderTheme::Dark)),
            ReaderTheme::Dark
        );
    }

    #[test]
    fn chapter_first_page_lookup_bounds() {
        assert_eq!(chapter_first_page(&[0, 5, 9], 0), Some(1), "章首页 1 基");
        assert_eq!(chapter_first_page(&[0, 5, 9], 1), Some(6));
        assert_eq!(chapter_first_page(&[0, 5, 9], 2), Some(10));
        assert_eq!(chapter_first_page(&[0, 5, 9], 3), None, "越界 None");
        assert_eq!(chapter_first_page(&[], 0), None);
    }

    #[test]
    fn page_position_self_signed_roundtrip() {
        assert_eq!(page_position_token(42), "p42", "自签格式 BOO-G03");
        assert_eq!(parse_page_position("p42"), Some(42));
        assert_eq!(parse_page_position("42"), Some(42), "兼容裸数字");
        assert_eq!(parse_page_position(" p7 "), Some(7), "先 trim");
        assert_eq!(parse_page_position("p0"), None, "拒 0");
        assert_eq!(parse_page_position("0"), None);
        assert_eq!(parse_page_position("-1"), None, "拒负");
        assert_eq!(parse_page_position("p"), None);
        assert_eq!(parse_page_position(""), None);
        assert_eq!(parse_page_position("pabc"), None, "拒非数字");
        // 服务端语义不透明串原样透传（解析失败路径由 bookmark_line 承接）。
        assert_eq!(parse_page_position("epubcfi(/2/4/10)"), None);
        assert_eq!(parse_page_position(&page_position_token(9)), Some(9));
    }

    // ====== 文案族 ======

    #[test]
    fn format_progress_line_three_states() {
        assert_eq!(
            format_progress_line(3, Some(10), 30),
            "第 3 / 10 页 · 30%",
            "total 已知"
        );
        assert_eq!(
            format_progress_line(3, None, 0),
            "第 3 页 · 进度未知",
            "total 缺失"
        );
        assert_eq!(
            format_progress_line(3, Some(0), 0),
            "第 3 页 · 进度未知",
            "total=0 同缺失"
        );
    }

    #[test]
    fn format_tts_line_four_states_and_empty() {
        assert_eq!(
            format_tts_line(ReaderTtsState::Idle, 0, 0),
            "本页无可朗读文本",
            "空段表优先判"
        );
        assert_eq!(format_tts_line(ReaderTtsState::Idle, 0, 5), "跟读未开始");
        assert_eq!(
            format_tts_line(ReaderTtsState::Speaking, 2, 5),
            "朗读中 · 第 3 / 5 段",
            "段号 1 基化"
        );
        assert_eq!(
            format_tts_line(ReaderTtsState::Paused, 0, 5),
            "已暂停 · 第 1 / 5 段"
        );
        assert_eq!(
            format_tts_line(ReaderTtsState::Finished, 4, 5),
            "本页朗读完成"
        );
    }

    #[test]
    fn bookmark_line_humanizes_kinds_and_positions() {
        // 自签位置 → 「第 N 页」。
        assert_eq!(
            bookmark_line(&sample_bookmark(BOOKMARK_KIND_BOOKMARK, Some("p7"), None)),
            "书签 · 第 7 页"
        );
        // kind 闭集外 → 书签兜底（UI 只读不写语义）。
        assert_eq!(
            bookmark_line(&sample_bookmark(BOOKMARK_KIND_NOTE, None, None)),
            "笔记 · 位置 未知"
        );
        // 服务端不透明串原样透传。
        assert_eq!(
            bookmark_line(&sample_bookmark(
                BOOKMARK_KIND_BOOKMARK,
                Some("epubcfi(/2/4/10)"),
                None
            )),
            "书签 · 位置 epubcfi(/2/4/10)"
        );
        // note 非空追加；空白 note 忽略。
        assert_eq!(
            bookmark_line(&sample_bookmark(
                BOOKMARK_KIND_NOTE,
                Some("p3"),
                Some("写得好")
            )),
            "笔记 · 第 3 页 · 写得好"
        );
        assert_eq!(
            bookmark_line(&sample_bookmark(
                BOOKMARK_KIND_NOTE,
                Some("p3"),
                Some("   ")
            )),
            "笔记 · 第 3 页"
        );
    }

    #[test]
    fn reader_request_label_covers_all_variants() {
        let viewport = Viewport {
            width_px: 800.0,
            height_px: 600.0,
        };
        assert_eq!(
            reader_request_label(&ReaderRequest::OpenBook {
                book_id: "b1".into()
            }),
            "打开书籍"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::Repaginate {
                book_id: "b1".into(),
                typography: Typography::default(),
                font_scale: 1.0,
                viewport,
            }),
            "重排版面"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::SaveProgress {
                book_id: "b1".into(),
                position: "p3".into(),
                percent: 30,
            }),
            "保存进度"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::AddBookmark {
                book_id: "b1".into(),
                position: "p3".into(),
            }),
            "添加书签"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::RemoveBookmark { id: "m1".into() }),
            "删除书签"
        );
        assert_eq!(
            reader_request_label(&ReaderRequest::TtsStart {
                page_text: "你好。".into(),
                config: TtsConfig::default(),
            }),
            "开始朗读"
        );
        assert_eq!(reader_request_label(&ReaderRequest::TtsPause), "暂停朗读");
        assert_eq!(reader_request_label(&ReaderRequest::TtsResume), "继续朗读");
        assert_eq!(reader_request_label(&ReaderRequest::TtsStop), "停止朗读");
        assert_eq!(reader_request_label(&ReaderRequest::TtsNext), "下一段");
        assert_eq!(reader_request_label(&ReaderRequest::TtsPrev), "上一段");
        // 反馈句式（与 media 页同一句式）。
        assert_eq!(
            reader_feedback("打开书籍", "网络不可达"),
            "打开书籍失败：网络不可达"
        );
    }

    // ====== 镜像函数族（D-RT-01：判据与 hermitix-book 同源双跑） ======

    #[test]
    fn split_segments_mirrors_domain_boundaries() {
        // 句末标点（发声/高亮以整句为单位）。
        assert_eq!(split_segments("你好。世界！"), vec!["你好。", "世界！"]);
        assert_eq!(
            split_segments("Hello world. Next one."),
            vec!["Hello world.", "Next one."]
        );
        assert_eq!(split_segments("走？\n停……；来"), vec!["走？", "停……", "来"]);
        // ASCII '.' 后非空白不切（小数 guard）。
        assert_eq!(split_segments("pi is 3.14 ok"), vec!["pi is 3.14 ok"]);
        // 空白-only 与空文本 → 空表。
        assert!(split_segments("").is_empty());
        assert!(split_segments("   \n\t ").is_empty());
        // 段内 trim（标点后空格不产空段）。
        assert_eq!(split_segments("你好。 世界。"), vec!["你好。", "世界。"]);
    }

    #[test]
    fn split_segments_hard_splits_overlong_like_domain() {
        let long: String = "字".repeat(MAX_SEGMENT_CHARS * 2 + 7);
        let segs = split_segments(&long);
        assert_eq!(segs.len(), 3, "超长段硬切");
        assert_eq!(segs[0].chars().count(), MAX_SEGMENT_CHARS);
        assert_eq!(segs[1].chars().count(), MAX_SEGMENT_CHARS);
        assert_eq!(segs[2].chars().count(), 7);
        // 切点落在内部空白上：块 trim 后入表。
        let spaced: String = "字".repeat(MAX_SEGMENT_CHARS - 1) + " " + "语语语";
        let spaced_segs = split_segments(&spaced);
        assert_eq!(spaced_segs.len(), 2, "119字+空格+3语 硬切两块");
        assert_eq!(spaced_segs[0].chars().count(), MAX_SEGMENT_CHARS - 1);
        assert_eq!(spaced_segs[1], "语语语", "末块 trim 无前导空格");
        assert!(
            !spaced_segs[0].ends_with(' '),
            "全尺寸块也 trim（边界恰落空格）"
        );
    }

    #[test]
    fn normalize_config_clamps_and_falls_back() {
        let c = normalize_config(TtsConfig {
            rate: 9.0,
            volume: -1.0,
        });
        assert_eq!((c.rate, c.volume), (2.0, 0.0), "越界夹区间");
        let nan = normalize_config(TtsConfig {
            rate: f32::NAN,
            volume: f32::INFINITY,
        });
        assert_eq!(nan, TtsConfig::default(), "非有限回落默认");
        assert_eq!(TtsConfig::default().rate, 1.0);
        assert_eq!(TtsConfig::default().volume, 0.8);
    }

    #[test]
    fn loaded_book_payload_clones_and_compares() {
        let book = LoadedBook {
            book_id: "b1".into(),
            title: "夜航西飞".into(),
            author: Some("柏瑞尔·马卡姆".into()),
            toc: vec![TocRow {
                label: "第一章".into(),
                chapter: 0,
            }],
            chapter_starts: vec![0, 5],
            pages: vec![PageView {
                chapter: 0,
                text: "夜航开始了。".into(),
            }],
            position: pos(3, Some(120)),
            typography: Typography::default(),
            bookmarks: vec![sample_bookmark(BOOKMARK_KIND_BOOKMARK, Some("p3"), None)],
        };
        let cloned = book.clone();
        assert_eq!(book, cloned, "事件载荷可克隆等值");
        assert_eq!(cloned.pages.len(), 1);
        assert_eq!(cloned.toc[0].chapter, 0);
        assert_eq!(cloned.chapter_starts, vec![0, 5]);
    }

    #[test]
    fn design_tokens_pinned() {
        // 设计令牌钉死（05 §368 / FM-BOO-12 / 边缘区口径）。
        assert_eq!(TOOLBAR_AUTO_HIDE_MS, 3_000);
        assert_eq!(REPAGINATE_DEBOUNCE_MS, 300);
        assert_eq!(EDGE_ZONE_RATIO, 0.25);
        assert_eq!(MAX_SEGMENT_CHARS, 120);
        assert_eq!(BOOKMARK_KIND_BOOKMARK, "bookmark");
        assert_eq!(BOOKMARK_KIND_NOTE, "note");
        // ReaderTtsState 默认=Idle（未起播）。
        assert_eq!(ReaderTtsState::default(), ReaderTtsState::Idle);
    }
}
