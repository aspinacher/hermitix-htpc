//! 图片域页（2026-12-05 首批：VIS-01/02 时间线只读网格 + VIS-11 详情/原图查看）。
//! 页面 vision.photos┃功能点 VIS-01/02/11┃契约锚点：盘点图片领域（photos GET
//! limit 1..500 默认 60 + offset 无 total → 空批/短批终止翻页 T-VIS-03。
//
//! 纪律：UI 零网络直连——请求经 app 桥；纯函数族与 GTK 分层，单测不构造控件。
//
//! 文件布局（2026-12-07 规则 22 拆分，母文件留指针）：
//! - `vision/types.rs`：DTO/enum/请求-事件/ViewMode + 纯函数族；
//! - `vision/page.rs`：VisionPage impl（控件树/wire/渲柃，结构体定义在本文件）；
//! - 本文件：模块装配 + 单测。

pub mod types;

pub use types::*;

pub(crate) mod page;

pub use page::VisionPage;

pub mod widgets;

pub(crate) mod wire;

pub(crate) mod render;

pub mod smoke;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_guard_accepts_trimmed_name() {
        assert_eq!(tag_guard("  风景  "), Some("风景".to_string()));
    }

    #[test]
    fn tag_guard_rejects_blank_overlong_and_separators() {
        // 反例 1：空白（trim 后空）。
        assert_eq!(tag_guard("   "), None);
        // 反例 2：超 64 字。
        let long = "x".repeat(65);
        assert_eq!(tag_guard(&long), None);
        // 反例 3：csv 分隔符（逗号/分号/顿号）——服务端聚合列禁拆，本地预检拒发。
        assert_eq!(tag_guard("a,b"), None);
        assert_eq!(tag_guard("a;b"), None);
        assert_eq!(tag_guard("a、b"), None);
        // 反例 4：服务端口径（;; 聚合分隔符与 |）——与 requireSafeTagName 对齐。
        assert_eq!(tag_guard("a;;b"), None);
        assert_eq!(tag_guard("a|b"), None);
        // 正例：恰好 64 字边界可过。
        let edge = "y".repeat(64);
        assert_eq!(tag_guard(&edge), Some(edge));
    }

    #[test]
    fn tag_line_renders_count_and_missing() {
        let row = BrowseRow {
            id: "t1".to_string(),
            name: "风景".to_string(),
            count: Some(3),
        };
        assert_eq!(tag_line(&row), "风景 · 3 张");
        let row2 = BrowseRow {
            id: "t2".to_string(),
            name: "待同步".to_string(),
            count: None,
        };
        assert_eq!(tag_line(&row2), "待同步 · 照片数未同步");
    }

    #[test]
    fn tags_browse_empty_text_is_explicit() {
        assert!(browse_empty_text(ViewMode::Tags).contains("暂无标签"));
    }
    #[test]
    fn membership_target_requires_both_sides() {
        assert_eq!(membership_target(None, None), None);
        assert_eq!(membership_target(Some("a1".to_string()), None), None);
        assert_eq!(membership_target(None, Some("p1".to_string())), None);
        assert_eq!(
            membership_target(Some("a1".to_string()), Some("p1".to_string())),
            Some(("a1".to_string(), "p1".to_string()))
        );
        assert_eq!(
            membership_hint(None, Some("p1".to_string())),
            "请先点选一个相册（相册列表行）"
        );
        assert_eq!(
            membership_hint(Some("a1".to_string()), None),
            "请先打开一张照片（查看器）"
        );
    }

    #[test]
    fn batch_count_line_renders_selection() {
        assert_eq!(batch_count_line(0), "已选 0 张");
        assert_eq!(batch_count_line(3), "已选 3 张");
    }

    #[test]
    fn interval_secs_at_maps_presets() {
        assert_eq!(interval_secs_at(0), 3);
        assert_eq!(interval_secs_at(1), 5);
        assert_eq!(interval_secs_at(2), 10);
        assert_eq!(interval_secs_at(3), 30);
        assert_eq!(interval_secs_at(9), 5, "越界回落默认档");
    }

    #[test]
    fn slideshow_caption_line_covers_count_and_text() {
        assert_eq!(
            slideshow_caption_line(0, 5, None),
            "第 1 / 5 张",
            "无解说=纯计数"
        );
        assert_eq!(
            slideshow_caption_line(2, 5, Some("  家人合影  ".to_string())),
            "第 3 / 5 张 · 家人合影",
            "有解说=拼接 trim 后文本"
        );
    }

    #[test]
    fn parse_tag_list_splits_dedupes_and_caps() {
        assert_eq!(
            parse_tag_list("旅行、旅行, 家人;孩子 假期"),
            vec![
                "旅行".to_string(),
                "家人".to_string(),
                "孩子".to_string(),
                "假期".to_string()
            ],
            "分隔符统一、去重保序"
        );
        assert_eq!(parse_tag_list("   "), Vec::<String>::new(), "纯空白=空列表");
        let many: Vec<String> = (0..15).map(|i| format!("t{i}")).collect();
        assert_eq!(parse_tag_list(&many.join(",")).len(), 10, "上限 10 个");
    }

    #[test]
    fn album_name_guard_rejects_blank_without_request() {
        assert_eq!(album_name_guard("   "), None, "空白名不得发起请求");
        assert_eq!(album_name_guard("  旅行  "), Some("旅行".to_string()));
    }

    fn item(id: &str, taken: Option<&str>, favorite: bool) -> PhotoItem {
        PhotoItem {
            id: id.to_string(),
            taken_at: taken.map(str::to_string),
            favorite,
        }
    }

    #[test]
    fn tile_caption_marks_favorite_and_blank_date() {
        assert_eq!(
            tile_caption(&item("p1", Some("2026-01-02"), false)),
            "2026-01-02"
        );
        assert_eq!(
            tile_caption(&item("p1", Some("2026-01-02"), true)),
            "★ 2026-01-02"
        );
        assert_eq!(tile_caption(&item("p1", None, false)), "未注明日期");
        assert_eq!(
            tile_caption(&item("p1", Some("   "), false)),
            "未注明日期",
            "空白日期不编造"
        );
    }

    #[test]
    fn file_names_reject_traversal_and_normalize_ext() {
        assert_eq!(thumb_file_name(" p1 ").as_deref(), Some("p1.img"));
        assert_eq!(thumb_file_name("../escape"), None);
        assert_eq!(thumb_file_name("a/b"), None);
        assert_eq!(
            original_file_name("p1", Some(".JPG")).as_deref(),
            Some("p1.jpg")
        );
        assert_eq!(original_file_name("p1", None).as_deref(), Some("p1.img"));
        assert_eq!(
            original_file_name("p1", Some("tar.gz")),
            Some("p1.img".to_string()),
            "非法扩展名（含点号/超长）回落 img——内容嗅探解码，不因后缀可疑拒绝整张照片"
        );
        assert_eq!(
            original_file_name("p1", Some("..")).as_deref(),
            Some("p1.img"),
            "点号格式归一提空后回落 img（id 穿越判据在名称函数内已独立生效）"
        );
    }

    fn brow(id: &str, name: &str, count: Option<i64>) -> BrowseRow {
        BrowseRow {
            id: id.to_string(),
            name: name.to_string(),
            count,
        }
    }

    #[test]
    fn browse_lines_report_count_or_missing() {
        assert_eq!(album_line(&brow("a1", "旅行", Some(12))), "旅行 · 12 张");
        assert_eq!(album_line(&brow("a1", "旅行", None)), "旅行 · 计数未同步");
        assert_eq!(category_line(&brow("c1", "风景", Some(3))), "风景 · 3 张");
    }

    #[test]
    fn filter_banner_hidden_without_filter() {
        assert_eq!(filter_banner(None), None);
        assert_eq!(
            filter_banner(Some("旅行")),
            Some("筛选：旅行（点右侧清除恢复全量）".to_string())
        );
    }

    #[test]
    fn browse_empty_text_names_the_mode() {
        assert!(browse_empty_text(ViewMode::Albums).contains("暂无相册"));
        assert!(browse_empty_text(ViewMode::Categories).contains("暂无分类"));
        assert_eq!(browse_empty_text(ViewMode::Timeline), empty_text());
    }

    #[test]
    fn upload_status_covers_three_states() {
        assert_eq!(upload_status("a.jpg", None), "上传中：a.jpg");
        assert_eq!(upload_status("a.jpg", Some(Ok(()))), "已上传：a.jpg");
        assert_eq!(
            upload_status("a.jpg", Some(Err("体积超限"))),
            "上传失败：a.jpg — 体积超限"
        );
    }

    #[test]
    fn upload_name_takes_last_segment() {
        assert_eq!(upload_name("D:/pics/a.jpg"), "a.jpg");
        assert_eq!(
            upload_name("D:/pics/"),
            "pics",
            "尾斜杠路径在 Windows Path 语义下末段=目录名（与 POSIX 不同）——按平台事实断言"
        );
        assert_eq!(
            upload_name("  "),
            "未命名文件",
            "纯空白末段按未命名处理（禁把空白当文件名）"
        );
    }

    fn trash_row(id: &str, deleted_at: Option<&str>, days: Option<i64>) -> TrashRowView {
        TrashRowView {
            id: id.to_string(),
            deleted_at: deleted_at.map(str::to_string),
            days_remaining: days,
            expiring_soon: false,
        }
    }

    #[test]
    fn trash_row_line_reports_deadline_honestly() {
        assert_eq!(
            trash_row_line(&trash_row("p1", Some("2026-12-01T10:00:00Z"), Some(12))),
            "已删于 2026-12-01T10:00:00Z · 剩 12 天"
        );
        assert_eq!(
            trash_row_line(&trash_row("p1", Some("2026-12-01T10:00:00Z"), Some(-1))),
            "已删于 2026-12-01T10:00:00Z · 已过期（待清理）"
        );
        assert_eq!(
            trash_row_line(&trash_row("p1", None, None)),
            "已删于未知时间 · 期限未知",
            "缺失时间/期限不编造"
        );
    }

    #[test]
    fn delete_confirm_label_two_step() {
        assert_eq!(delete_confirm_label(false), "删除");
        assert_eq!(delete_confirm_label(true), "再点一次确认删除");
    }

    #[test]
    fn purge_done_line_reports_zero() {
        assert_eq!(purge_done_line(0), "无到期镜像需要清理");
        assert_eq!(purge_done_line(3), "已清理 3 条过期镜像");
    }

    #[test]
    fn can_load_more_uses_short_batch_termination() {
        assert!(can_load_more(60, 60), "满批=可能还有下一页");
        assert!(!can_load_more(37, 60), "短批=服务端已无更多");
        assert!(!can_load_more(0, 60), "空批=终止");
    }

    #[test]
    fn detail_line_covers_all_and_missing_columns() {
        let view = PhotoDetailView {
            id: "p1".to_string(),
            taken_at: Some("2026-01-02T10:00:00Z".to_string()),
            dimensions: Some("1920×1080".to_string()),
            format: Some("JPEG".to_string()),
            categories: vec!["旅行".to_string(), "家庭".to_string()],
            annotations: 3,
        };
        assert_eq!(
            detail_line(&view),
            "2026-01-02T10:00:00Z · 1920×1080 · JPEG · 2 个分类 · 3 条批注"
        );
        let bare = PhotoDetailView {
            id: "p2".to_string(),
            taken_at: None,
            dimensions: None,
            format: None,
            categories: Vec::new(),
            annotations: 0,
        };
        assert_eq!(detail_line(&bare), "未注明日期 · 0 条批注");
    }
}
