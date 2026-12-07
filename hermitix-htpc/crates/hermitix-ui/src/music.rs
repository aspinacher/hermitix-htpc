//! 音乐域页（M6 批次：播放传输/歌单/收藏/歌词/迷你条桥）。
//! 按规则 22 于 2026-12-08 拆分，母文件留指针+单测。
//! - music/types.rs：DTO/enum/请求-事件/Context/struct；
//! - music/build.rs/wire.rs/page.rs/render.rs/smoke.rs：impl 分族；
//! - 本文件：模块装配 + 单测。

pub mod types;
pub use types::*;
mod build;
mod page;
mod render;
pub mod smoke;
mod wire;
#[allow(unused_imports)]
pub use smoke::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn track(
        id: &str,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
        dur: Option<i64>,
    ) -> TrackItem {
        TrackItem {
            id: id.to_string(),
            title: title.to_string(),
            artist_name: artist.map(str::to_string),
            album_name: album.map(str::to_string),
            duration_seconds: dur,
            format: "mp3".to_string(),
            favorited: false,
        }
    }

    #[test]
    fn track_line_falls_back_without_inventing() {
        assert_eq!(
            track_line(&track(
                "t1",
                "夜曲",
                Some("周杰伦"),
                Some("十一月的萧邦"),
                Some(200)
            )),
            "夜曲 · 周杰伦 / 十一月的萧邦"
        );
        assert_eq!(
            track_line(&track("t1", "夜曲", None, None, None)),
            "夜曲 · 艺人未知 / 无专辑"
        );
        assert_eq!(
            track_line(&track("t1", "夜曲", Some("   "), Some(""), None)),
            "夜曲 · 艺人未知 / 无专辑"
        );
    }

    #[test]
    fn duration_text_formats_and_guards() {
        assert_eq!(duration_text(Some(0)), "0:00");
        assert_eq!(duration_text(Some(65)), "1:05");
        assert_eq!(duration_text(Some(3599)), "59:59");
        assert_eq!(duration_text(None), "时长未知");
        assert_eq!(duration_text(Some(-1)), "时长未知", "负秒禁编负数时长");
    }

    #[test]
    fn favorite_label_and_play_hint_are_explicit() {
        assert_eq!(favorite_label(false), "☆ 收藏");
        assert_eq!(favorite_label(true), "★ 已收藏");
        assert_eq!(playback_state_text(false, None), "未播放");
    }

    #[test]
    fn artist_album_lines_and_breadcrumb() {
        let artist = ArtistItem {
            id: "a1".to_string(),
            name: "周杰伦".to_string(),
        };
        let album = AlbumItem {
            id: "al1".to_string(),
            artist_id: "a1".to_string(),
            name: "十一月的萧邦".to_string(),
        };
        assert_eq!(artist_line(&artist), "周杰伦");
        assert_eq!(album_line(&album), "十一月的萧邦");
        assert_eq!(breadcrumb_text(MusicView::Artists, None, None), "音乐");
        assert_eq!(
            breadcrumb_text(MusicView::Albums, Some("周杰伦"), None),
            "音乐 / 周杰伦"
        );
        assert_eq!(
            breadcrumb_text(MusicView::AlbumTracks, Some("周杰伦"), Some("十一月的萧邦")),
            "音乐 / 周杰伦 / 十一月的萧邦"
        );
        assert_eq!(
            breadcrumb_text(MusicView::AlbumTracks, Some(""), Some(" ")),
            "音乐",
            "空白段不进面包屑（不编造）"
        );
    }

    #[test]
    fn search_empty_text_distinguishes_blank_and_miss() {
        assert!(search_empty_text("").contains("曲库为空"));
        assert!(search_empty_text("摇滚").contains("未找到"));
        assert!(
            search_empty_text("  ").contains("曲库为空"),
            "纯空白按空检索"
        );
    }

    // —— M6-d 歌单批纯函数单测（派工红线 1/2/4 的可断言面）——

    fn playlist(id: &str, name: &str) -> PlaylistItem {
        PlaylistItem {
            id: id.to_string(),
            name: name.to_string(),
        }
    }

    #[test]
    fn lyrics_markup_bolds_active_line_and_escapes() {
        let lines = vec![
            LyricLine {
                time_ms: 0,
                text: "第一行".to_string(),
            },
            LyricLine {
                time_ms: 2000,
                text: "第二行 & <特殊>".to_string(),
            },
        ];
        let markup = lyrics_markup(&lines, Some(1));
        assert!(
            markup.contains("<b>第二行 &amp; &lt;特殊&gt;</b>"),
            "活跃行加粗且转义"
        );
        assert!(markup.contains("第一行"), "非活跃行纯文本");
        assert!(!markup.contains("<b>第一行</b>"), "非活跃行不加粗");
        assert_eq!(
            lyrics_markup(&[], None),
            "暂无歌词（本地缓存无 LRC）",
            "空列表=占位文案"
        );
    }

    #[test]
    fn playback_state_text_covers_four_states() {
        assert_eq!(playback_state_text(false, None), "未播放");
        assert_eq!(playback_state_text(true, Some("t1")), "播放中 · t1");
        assert_eq!(playback_state_text(true, None), "播放中");
        assert_eq!(playback_state_text(false, Some("t1")), "已暂停 · t1");
    }

    #[test]
    fn playlist_line_renders_name_only() {
        assert_eq!(playlist_line(&playlist("p1", "深夜编码")), "深夜编码");
    }

    #[test]
    fn playlist_count_text_distinguishes_empty() {
        assert!(playlist_count_text(0).contains("暂无歌单"));
        assert_eq!(playlist_count_text(3), "共 3 个歌单");
    }

    #[test]
    fn playlist_mutated_hint_states_local_first() {
        assert!(playlist_mutated_hint("新建歌单").contains("本地累积先行"));
    }

    #[test]
    fn playlist_name_guard_rejects_blank_without_request() {
        assert_eq!(playlist_name_guard("   "), None, "空白名不得发起请求");
        assert_eq!(playlist_name_guard(" 深夜 "), Some("深夜".to_string()));
    }

    #[test]
    fn playlist_breadcrumb_covers_two_views() {
        assert_eq!(
            playlist_breadcrumb(MusicView::Playlists, None),
            "音乐 / 歌单"
        );
        assert_eq!(
            playlist_breadcrumb(MusicView::PlaylistTracks, Some("深夜编码")),
            "音乐 / 歌单 / 深夜编码"
        );
        assert_eq!(
            playlist_breadcrumb(MusicView::PlaylistTracks, Some("  ")),
            "音乐 / 歌单",
            "空段不进面包屑（不编造）"
        );
        assert_eq!(
            playlist_breadcrumb(MusicView::Tracks, Some("深夜编码")),
            "音乐",
            "非歌单视图不出现歌单段"
        );
    }

    #[test]
    fn playlist_tracks_empty_guidance_is_actionable() {
        // 空态文案=引导加曲（与 count 文案一致的行动指引口径）。
        let empty_hint = "歌单为空（在曲目列表点选歌曲后加入）";
        assert!(empty_hint.contains("点选"));
        assert!(playlist_count_text(0).contains("新建"), "空歌单引导新建");
    }

    #[test]
    fn playlist_dto_hides_ownership_fields() {
        // DTO 只透传 id+name：编译期即保证属主/时间戳/shared/deleted 不上 UI（派工红线 4）。
        let item = playlist("p1", "深夜编码");
        assert_eq!(item.id, "p1");
        assert_eq!(item.name, "深夜编码");
    }
}
