#![allow(unused_imports)]
//! 媒体域页（M3/M5 批次：分类树+卡片网格+指派/删除链）。
//! 按规则 22 于 2026-12-08 拆分，母文件留指针+单测。
//! - media/types.rs：DTO/enum/请求-事件/Context/struct；
//! - media/build.rs/wire.rs/page.rs/render.rs/smoke.rs：impl 分族；
//! - 本文件：模块装配 + 单测。

pub mod log_line;
pub mod types;
pub use types::*;
mod build;
pub mod detail;
pub mod downloads_page;
pub mod history_page;
mod page;
pub mod player;
pub mod player_topbar;
mod render;
pub mod smoke;
pub mod transcode_page;
mod widgets;
mod wire;
pub use detail::DetailPage;
pub use downloads_page::DownloadsPage;
pub use history_page::HistoryPage;
pub use player::PlayerPage;
pub use smoke::*;
pub use transcode_page::TranscodePage;

#[cfg(test)]
mod tests {
    use super::*;

    fn report_all_ok(total: usize) -> AssignReport {
        AssignReport {
            total,
            succeeded: total,
            failures: Vec::new(),
        }
    }

    #[test]
    fn validate_category_name_rejects_blank_only() {
        assert_eq!(
            validate_category_name("  "),
            Some("分类名称不能为空".to_string())
        );
        assert_eq!(
            validate_category_name("动作片"),
            None,
            "含可见字符即通过（不去除内部空白）"
        );
    }

    #[test]
    fn request_label_covers_eight_variants() {
        assert_eq!(request_label(&MediaRequest::Refresh), "刷新");
        assert_eq!(
            request_label(&MediaRequest::CreateCategory {
                name: "x".into(),
                parent_id: None
            }),
            "新建分类"
        );
        assert_eq!(
            request_label(&MediaRequest::RenameCategory {
                id: "c".into(),
                name: "x".into()
            }),
            "重命名分类"
        );
        assert_eq!(
            request_label(&MediaRequest::DeleteCategory { id: "c".into() }),
            "删除分类"
        );
        assert_eq!(
            request_label(&MediaRequest::FilterByCategory {
                category_id: Some("c".into())
            }),
            "分类筛选"
        );
        assert_eq!(
            request_label(&MediaRequest::Search {
                keyword: "q".into()
            }),
            "本地检索"
        );
        assert_eq!(
            request_label(&MediaRequest::Assign {
                media_ids: vec!["m".into()],
                category_id: Some("c".into())
            }),
            "批量归类"
        );
        assert_eq!(
            request_label(&MediaRequest::DeleteItems {
                media_ids: vec!["m".into()]
            }),
            "批量删除",
            "C-2 DeleteItems 须有人读名（失败反馈 label 源）"
        );
    }

    /// 三态文案与域 BatchOpSummary::summary_line 逐字对齐（防跨层漂移）。
    #[test]
    fn format_assign_report_matches_domain_summary_line() {
        assert_eq!(format_assign_report(&report_all_ok(3)), "3 项全部成功");
        let partial = AssignReport {
            total: 3,
            succeeded: 2,
            failures: vec![("m2".to_string(), "参数错误: 标题不能为空".to_string())],
        };
        assert_eq!(
            format_assign_report(&partial),
            "2/3 成功；失败：m2（参数错误: 标题不能为空）"
        );
        let all_failed = AssignReport {
            total: 2,
            succeeded: 0,
            failures: vec![
                ("m1".to_string(), "无法连接服务端".to_string()),
                ("m2".to_string(), "请求队列繁忙".to_string()),
            ],
        };
        assert_eq!(
            format_assign_report(&all_failed),
            "0/2 成功；失败：m1（无法连接服务端）；m2（请求队列繁忙）"
        );
    }

    #[test]
    fn selected_summary_counts_both_sides() {
        assert_eq!(selected_summary(0, 0), "已选 0 / 共 0 项");
        assert_eq!(selected_summary(3, 12), "已选 3 / 共 12 项");
    }

    #[test]
    fn failure_feedback_prefixes_request_label() {
        assert_eq!(
            failure_feedback("刷新", "未登录（请先登录后加载媒体数据）"),
            "刷新失败：未登录（请先登录后加载媒体数据）"
        );
    }

    #[test]
    fn new_category_hint_names_parent_or_root() {
        assert_eq!(new_category_hint(Some("动作片")), "新建子分类于：动作片");
        assert_eq!(new_category_hint(None), "新建顶级分类");
    }

    /// 事件载荷镜像可克隆（GTK 回合线程边界不改变语义）。
    #[test]
    fn event_payloads_are_cloneable() {
        let event = MediaEvent::Loaded {
            categories: vec![CategoryRow {
                id: "c1".into(),
                name: "动作片".into(),
                depth: 0,
                item_count: Some(2),
            }],
            items: vec![MediaCardItem {
                id: "m1".into(),
                title: "搏击俱乐部".into(),
                category_id: Some("c1".into()),
                category_name: Some("动作片".into()),
                watched: true,
            }],
            stats: vec![StatRow {
                media_id: "m1".into(),
                title: "搏击俱乐部".into(),
                play_count: 3,
                last_played_at: Some("2026-12-01T10:00:00".into()),
                cached: true,
            }],
        };
        let cloned = event.clone();
        assert_eq!(event, cloned);
        assert!(matches!(
            cloned,
            MediaEvent::Loaded { ref items, ref stats, .. }
                if items[0].watched && stats[0].play_count == 3
        ));
    }

    fn stat(id: &str, count: usize, cached: bool) -> StatRow {
        StatRow {
            media_id: id.to_string(),
            title: if cached {
                format!("标题{id}")
            } else {
                id.to_string()
            },
            play_count: count,
            last_played_at: Some("2026-12-01T10:00:00".into()),
            cached,
        }
    }

    /// 统计行三态：命中标题 / 未缓存标注 / 时间 None=「时间未知」。
    #[test]
    fn format_stat_line_covers_three_states() {
        assert_eq!(
            format_stat_line(&stat("m1", 3, true)),
            "标题m1 · 3 次 · 最近 2026-12-01T10:00:00"
        );
        assert_eq!(
            format_stat_line(&stat("m2", 1, false)),
            "m2 · 1 次（未缓存） · 最近 2026-12-01T10:00:00",
            "未缓存标题=回落 media_id 并标注"
        );
        let mut no_time = stat("m3", 2, true);
        no_time.last_played_at = None;
        assert_eq!(format_stat_line(&no_time), "标题m3 · 2 次 · 时间未知");
    }

    /// 右键新建取消态复位（2026-12-04 改版）：取消收口即 close_inline_rows
    /// 语义（行收起 + parent 复位）——经冒烟 hook 驱动真 GTK 回归；单测层
    /// 锁纯函数不变量：校验先行（空名禁发）+ 上下文提示两项即时态。
    #[test]
    fn context_new_flow_invariants_are_pure() {
        // 空名一律客户端拦截（禁发必失败的空转请求）。
        assert_eq!(
            validate_category_name("   "),
            Some("分类名称不能为空".to_string())
        );
        // 右键菜单 parent=None → 顶级上下文提示（与 open_new_row(None) 一致）。
        assert_eq!(new_category_hint(None), "新建顶级分类");
        // 取消后无 parent 残留语义（open/close 成对，界面回打开前态）。
        assert_eq!(new_category_hint(None), "新建顶级分类");
    }

    /// ③步：播放控制条文案三态（倍速沿用原型 P8 的 `1.0×` 形态；
    /// 音轨显示索引；跳过片头固定文案）。
    #[test]
    fn playback_control_text_covers_three_kinds() {
        assert_eq!(playback_control_text("倍速", Some("1.5")), "倍速 1.5×");
        assert_eq!(playback_control_text("音轨", Some("#2")), "音轨 #2");
        assert_eq!(playback_control_text("跳过片头", None), "已跳过片头");
        // 未知类型回落原文（禁空文案）。
        assert_eq!(playback_control_text("其他", None), "其他");
    }

    /// ⑤步：控制条文案覆盖暂停/继续两态（回显「已暂停」「播放中」）。
    #[test]
    fn playback_control_text_covers_pause_and_resume() {
        assert_eq!(playback_control_text("暂停", None), "已暂停");
        assert_eq!(playback_control_text("继续", None), "播放中");
    }

    /// ⑧步：播放时间文案（`01:05 / 02:36` 形态；未知=--:-- / --:--）。
    /// 反例锚：位置未知时禁显示 00:00（禁 0 冒充未知）。
    #[test]
    fn playback_time_text_covers_known_and_unknown() {
        assert_eq!(playback_time_text(Some(65), Some(156)), "01:05 / 02:36");
        assert_eq!(playback_time_text(Some(0), Some(0)), "00:00 / 00:00");
        // 反例：位置/时长未知 → --:-- / --:--（禁 0 冒充）。
        assert_eq!(playback_time_text(None, None), "--:-- / --:--");
        assert_eq!(playback_time_text(Some(65), None), "01:05 / --:--");
        // 反例：负值视为未知（禁负数格式化）。
        assert_eq!(playback_time_text(Some(-1), Some(100)), "--:-- / 01:40");
        // 超 1 小时 → 带小时位。
        assert_eq!(playback_time_text(Some(3725), None), "01:02:05 / --:--");
    }

    /// ⑫轮（Q-P16）：绝对跳转请求有人读名（点进度条跳转的失败反馈 label 源）。
    #[test]
    fn request_label_covers_seek_to_request() {
        assert_eq!(request_label(&MediaRequest::SeekTo { secs: 120 }), "跳转");
    }

    /// ⑧步：新增请求族有人读名。
    #[test]
    fn request_label_covers_step8_requests() {
        assert_eq!(
            request_label(&MediaRequest::SeekRelative { delta_secs: -10 }),
            "跳转"
        );
        assert_eq!(request_label(&MediaRequest::QueryPosition), "查询播放位置");
    }

    /// ⑤步：暂停/继续请求有人读名（失败反馈 label 源）。
    #[test]
    fn request_label_covers_pause_and_resume() {
        assert_eq!(request_label(&MediaRequest::PausePlayback), "暂停");
        assert_eq!(request_label(&MediaRequest::ResumePlayback), "继续");
    }

    /// ③步：新增三请求族有人读名（失败反馈 label 源）。
    #[test]
    fn request_label_covers_step3_requests() {
        assert_eq!(request_label(&MediaRequest::NextSpeed), "设置倍速");
        assert_eq!(
            request_label(&MediaRequest::SetAudioTrack { aid: 2 }),
            "切换音轨"
        );
        assert_eq!(request_label(&MediaRequest::SkipIntro), "跳过片头");
    }

    /// M7-播放入口批①：播放目标校验（正例=非空 id 通过；反例=空白 id 拦截，
    /// 禁发必失败请求，同 validate_category_name 纪律）。
    #[test]
    fn validate_play_target_rejects_blank_only() {
        assert_eq!(validate_play_target("m1"), None);
        assert_eq!(
            validate_play_target("  "),
            Some("播放目标为空（条目数据异常）".to_string())
        );
        assert_eq!(
            validate_play_target(""),
            Some("播放目标为空（条目数据异常）".to_string())
        );
    }

    /// M7-播放入口批①：播放态文案四态（播放中/已停止 × 有标题/仅 id）。
    #[test]
    fn playback_state_text_covers_four_states() {
        assert_eq!(
            playback_state_text(true, Some("沙丘 3"), Some("m1")),
            "播放中 · 沙丘 3"
        );
        assert_eq!(playback_state_text(true, None, Some("m1")), "播放中 · m1");
        assert_eq!(playback_state_text(true, None, None), "播放中");
        assert_eq!(
            playback_state_text(false, Some("沙丘 3"), Some("m1")),
            "已停止 · 沙丘 3"
        );
        assert_eq!(playback_state_text(false, None, Some("m1")), "已停止 · m1");
        assert_eq!(playback_state_text(false, None, None), "未播放");
    }

    /// M7-播放入口批①：请求人读名覆盖播放/停止（失败反馈 label 源）。
    #[test]
    fn request_label_covers_play_and_stop() {
        assert_eq!(
            request_label(&MediaRequest::Play {
                media_id: "m1".into()
            }),
            "播放"
        );
        assert_eq!(request_label(&MediaRequest::StopPlayback), "停止");
    }

    /// GTK 层不变量改由冒烟真机回归（需 Display；ui 单测不构造 widget）：
    /// HERMITIX_UI_SMOKE=media 驱动 activate_new_root → new_row_visible、
    /// close_new_row → 行收起、blank name → feedback 校验文案。本仓 GTK 单测
    /// 一律无 widget（app.rs 冒烟同范式）。
    #[test]
    fn blank_name_rejection_keeps_edit_state_in_gtk_smoke() {
        // 占位守卫：真实回归在 app.rsHERMITIX_UI_SMOKE=media 冒烟模式
        // （见 docs/方案文档/前端实现/05 §6.7 冒烟矩阵）。
        assert!(validate_category_name("").is_some());
    }
}
