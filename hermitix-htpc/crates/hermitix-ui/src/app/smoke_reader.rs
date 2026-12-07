// app smoke reader checks (rule-22 split 2026-12-07)
use crate::error::UiError;
use crate::learn::{CardItem, DeckItem, LearnPageContext};
use crate::login::LoginContext;
use crate::media::{CategoryRow, MediaCardItem, MediaPageContext, StatRow};
use crate::pages::{
    BOOKS_ID, GAMES_ID, HOME_ID, LEARN_ID, LOGIN_ID, MUSIC_ID, PHOTOS_ID, SETTINGS_ID, VIDEO_ID,
};
use crate::reader::ReaderPageContext;
use crate::server_settings::ServerSettingsContext;
use crate::theme::Appearance;
use gtk4::prelude::*;
use gtk4::Application;
use libadwaita::prelude::ComboRowExt;
#[allow(unused_imports)]
use std::rc::Rc;

/// 批次 RT-5：阅读器断言链（RT-4 宿主接线 + RT-3 UI 态机冒烟取证）；
/// RT-6 扩段：媒体键翻页与 TTS 段导航（`inject_media_key` 直渲分发语义）。
///
/// 设计口径（同 C-1 媒体范式）：`inject_loaded` 直渲（绕过桥）驱动页面状态机
/// → 翻页边界沉默 → 边缘点击/工具栏 → 媒体键翻页面（音量键面，与方向键同路）
/// → 面板互斥单开 → 夜间幂等可逆 → 四旋钮钳制 → P-RT-20 字号同步链
/// （sink 登记态 + 推达 1.5 档收敛 clamp(20×1.5)=30 + 无效档位保守不动）
/// → 书签两态
/// gate（未登录侧客户端直拒；已登录侧归 D-RT-14 单测 `current_user_id_
/// reflects_live_cell_writes`）→ TTS 切换链（`inject_tts_state` 驱动 UI 态
/// 机——真出声有可闻副作用，冒烟不制造，行为归 RT-2 单测）→ 媒体键 TTS 动作
/// （无崩溃分发 + 态不被同步改写）。断言全部落在
/// 主循环同步段（异步回合不可见于同步块，禁依赖）。收尾隐藏沉浸窗
/// （防销毁，close_request/Escape/工具栏退出三入口同款收敛）。
pub fn run_reader_checks(
    reader: Option<&crate::reader::ReaderPage>,
    reader_window: Option<&gtk4::ApplicationWindow>,
    // P-RT-20：字号同步通道（None 仅无 book 渠道；reader Some 时该槽恒已登记
    // ——登记在壳层 reader_page 构建段无条件执行，与 reader 句柄同生共死）。
    reader_scale_sync: Option<&crate::reader::FontScaleSyncCell>,
    window: &gtk4::ApplicationWindow,
) {
    let Some(reader) = reader else {
        return; // 无 book 渠道：reader 桥未接线，诚实跳过（禁渠道外假功能）
    };
    // 程序化入口：win.reader action 呈现沉浸窗（与书籍页「打开阅读器」同收口）。
    gtk4::gio::prelude::ActionGroupExt::activate_action(window, "reader", None);
    reader.inject_loaded(crate::reader::LoadedBook {
        book_id: "b1".into(),
        title: "春江花月夜".into(),
        author: Some("冒烟桥".into()),
        toc: vec![
            crate::reader::TocRow {
                label: "第一章".into(),
                chapter: 0,
            },
            crate::reader::TocRow {
                label: "第二章".into(),
                chapter: 1,
            },
        ],
        chapter_starts: vec![0, 2, 3],
        pages: vec![
            crate::reader::PageView {
                chapter: 0,
                text: "春江潮水连海平".into(),
            },
            crate::reader::PageView {
                chapter: 0,
                text: "海上明月共潮生".into(),
            },
            crate::reader::PageView {
                chapter: 1,
                text: "滟滟随波千万里".into(),
            },
        ],
        position: crate::reader::ReadingPosition {
            book_id: "b1".into(),
            page: 1,
            total_pages: Some(3),
        },
        typography: crate::reader::Typography::default(),
        bookmarks: vec![],
    });
    // 首排态：第 1/3 页，提示含书名与总页数。
    assert_eq!(reader.page_number(), 1, "首排应在第 1 页");
    assert_eq!(reader.total_pages(), Some(3));
    assert!(
        reader.progress_line().contains("第 1 / 3 页"),
        "进度行应为第 1/3 页：{}",
        reader.progress_line()
    );
    assert!(
        reader.feedback_text().contains("春江花月夜"),
        "开书提示应含书名：{}",
        reader.feedback_text()
    );
    // 翻页链：next 推进至末页边界沉默；prev 回落至首页边界沉默。
    reader.activate_next();
    assert_eq!(reader.page_number(), 2);
    reader.activate_next();
    assert_eq!(reader.page_number(), 3);
    reader.activate_next();
    assert_eq!(reader.page_number(), 3, "末页后翻应沉默（can_turn 前置）");
    reader.activate_prev();
    reader.activate_prev();
    assert_eq!(reader.page_number(), 1);
    reader.activate_prev();
    assert_eq!(reader.page_number(), 1, "首页前翻应沉默");
    // 边缘点击翻页 + 中段唤工具栏（三输入面之点击面取证）。
    reader.simulate_tap(0.98);
    assert_eq!(reader.page_number(), 2, "右缘点击应翻下页");
    let shown = reader.toolbar_visible();
    reader.simulate_tap(0.5);
    assert_ne!(
        reader.toolbar_visible(),
        shown,
        "中段点击应翻转工具栏可见性"
    );
    // 媒体键翻页面（三输入面之音量键面；inject 直渲分发语义——与方向键同路：
    // 边界沉默 + 翻页重置跟读会话）。真钩子只进 Windows 输入链路（RT-6）。
    reader.inject_media_key(crate::media_key::MediaKeyAction::PageNext);
    assert_eq!(reader.page_number(), 3, "音量上（下一页）应翻至第 3 页");
    reader.inject_media_key(crate::media_key::MediaKeyAction::PageNext);
    assert_eq!(
        reader.page_number(),
        3,
        "末页后音量上应沉默（turn 边界同路）"
    );
    reader.inject_media_key(crate::media_key::MediaKeyAction::PagePrev);
    reader.inject_media_key(crate::media_key::MediaKeyAction::PagePrev);
    assert_eq!(reader.page_number(), 1, "音量下（上一页）应回落至首页");
    reader.inject_media_key(crate::media_key::MediaKeyAction::PagePrev);
    assert_eq!(reader.page_number(), 1, "首页前音量下应沉默");
    reader.inject_media_key(crate::media_key::MediaKeyAction::PageNext);
    assert_eq!(reader.page_number(), 2, "复位至第 2 页供后续链");
    // 面板互斥单开：开新关旧；再点同钮收起。
    reader.activate_aa();
    assert!(reader.aa_open(), "Aa 面板应开");
    reader.activate_toc();
    assert!(
        !reader.aa_open() && reader.toc_open(),
        "目录开时应关旧面板（互斥单开）"
    );
    reader.activate_bookmarks();
    assert!(
        !reader.toc_open() && reader.bookmarks_open(),
        "书签开时应关目录"
    );
    reader.activate_tts_panel();
    assert!(
        !reader.bookmarks_open() && reader.tts_panel_open(),
        "TTS 开时应关书签"
    );
    reader.activate_tts_panel();
    assert!(!reader.tts_panel_open(), "再点同钮应收面板");
    // 夜间切换幂等可逆（night_toggle：Dark→Sepia，其余→Dark）。
    let before = reader.current_theme();
    reader.activate_night();
    let night = reader.current_theme();
    assert_eq!(night, crate::reader::night_toggle(before), "夜间切换口径");
    reader.activate_night();
    assert_eq!(reader.current_theme(), before, "夜间应可逆");
    // 四旋钮钳制（域 normalize 边界 12..32 / 1.2..2.0 / 0..0.25）。
    reader.set_font_size(99.0);
    assert_eq!(
        reader.typography_snapshot().font_size,
        32.0,
        "字号上限钳 32"
    );
    reader.set_font_size(2.0);
    assert_eq!(
        reader.typography_snapshot().font_size,
        12.0,
        "字号下限钳 12"
    );
    reader.set_line_height(9.0);
    assert_eq!(
        reader.typography_snapshot().line_height,
        2.0,
        "行高上限钳 2.0"
    );
    reader.set_margin(1.0);
    assert_eq!(reader.typography_snapshot().margin, 0.25, "边距上限钳 0.25");
    reader.set_font_size(20.0);
    // P-RT-20：运行期字号档同步链（销「构期快照永久失效」缺口）——壳层
    // reader_page 构建段已登记 sink（设置页外观变更回调经此触达
    // ReaderPage::set_font_scale）：推达 1.5 档后页内 scale 与生效字号须
    // 精确收敛；无效输入（0/NaN/负值）与同值调用保守不动（防抖幂等）。
    let sync_slot = reader_scale_sync.expect("reader Some 时字号同步通道应随壳层同在");
    {
        let slot = sync_slot.borrow();
        assert!(
            slot.is_some(),
            "阅读器页构建后字号同步 sink 应为 Some（构期快照缺口销项）"
        );
        let scale = slot.clone().expect("sink 已断言 Some");
        scale(1.5);
    }
    assert_eq!(
        reader.font_scale_value(),
        1.5,
        "同步通道应推达 1.5 字号档（构期快照外的运行期推达）"
    );
    assert_eq!(
        reader.effective_font_px(),
        30.0,
        "clamp(20×1.5, 12, 32)=30 精确收敛（非构期巧合）"
    );
    {
        let slot = sync_slot.borrow();
        let scale = slot.clone().expect("sink 已断言 Some");
        scale(0.0);
        scale(-1.0);
        scale(f32::NAN);
        scale(1.5); // 同值：空转不重排
    }
    assert_eq!(
        reader.font_scale_value(),
        1.5,
        "无效档位（0/负/NaN）与同值调用不得改动页内 scale"
    );
    assert_eq!(
        reader.effective_font_px(),
        30.0,
        "无效输入后生效字号保持 30"
    );
    // 生效字号口径 = clamp(20 × 阅读页当期 scale, 12, 32)——取页内现值防与
    // 持久化档位耦合；当期 scale 由同步链推达（1.5）。
    let page_scale = reader.font_scale_value();
    let expected = crate::reader::effective_font_size(&reader.typography_snapshot(), page_scale);
    assert_eq!(
        reader.effective_font_px(),
        expected,
        "生效字号应与页内 clamp 口径一致（当期 scale={page_scale}）"
    );
    // 四档叠加可达值抽查：构期 scale 已知，1.5 档叠加须精确命中而非巧合。
    assert!(
        (page_scale - 1.0).abs() < f32::EPSILON || (page_scale - 1.5).abs() < f32::EPSILON,
        "构期 scale 应为外观四档之一，实得 {page_scale}"
    );
    // 书签两态 gate：未登录态客户端直拒（属主不可判定）+ 零请求分发。
    reader.activate_bookmarks();
    reader.activate_bookmark_add();
    assert!(
        reader.feedback_text().contains("未登录"),
        "未登录添加书签应显式拒绝：{}",
        reader.feedback_text()
    );
    assert_eq!(reader.bookmark_count(), 0, "拒绝后书签数不得增长");
    // TTS 切换链（inject 驱动 UI 态机：Idle→Speaking→Paused→Finished）。
    reader.activate_tts_panel();
    reader.inject_tts_state(
        crate::reader::ReaderTtsState::Speaking,
        0,
        3,
        Some("春江潮水连海平".into()),
    );
    assert_eq!(reader.tts_state(), crate::reader::ReaderTtsState::Speaking);
    assert_eq!(reader.tts_highlight(), Some(0), "仅 Speaking 态有跟读高亮");
    assert!(
        reader.tts_preview_text().contains("春江潮水连海平"),
        "跟读预览应含当前段文本：{}",
        reader.tts_preview_text()
    );
    reader.inject_tts_state(crate::reader::ReaderTtsState::Paused, 1, 3, None);
    assert_eq!(reader.tts_state(), crate::reader::ReaderTtsState::Paused);
    assert_eq!(reader.tts_highlight(), None, "非 Speaking 态无高亮");
    reader.inject_tts_state(crate::reader::ReaderTtsState::Finished, 2, 3, None);
    assert_eq!(reader.tts_state(), crate::reader::ReaderTtsState::Finished);
    assert_eq!(reader.tts_segment_count(), 3);
    // 媒体键 TTS 动作（Next/Prev/Toggle 无崩溃分发；Finished 态 toggle 只发
    // TtsStart 请求不改写本地态——UI 态只认 ReaderEvent，同 D3 门禁口径）。
    reader.inject_media_key(crate::media_key::MediaKeyAction::TtsNext);
    reader.inject_media_key(crate::media_key::MediaKeyAction::TtsPrev);
    reader.inject_media_key(crate::media_key::MediaKeyAction::TtsToggle);
    assert_eq!(
        reader.tts_state(),
        crate::reader::ReaderTtsState::Finished,
        "媒体键动作不得同步改写跟读态（态只由事件驱动）"
    );
    // 收口：隐藏防销毁（close_request/Escape/工具栏退出三入口同款收敛）。
    if let Some(reader_window) = reader_window {
        reader_window.set_visible(false);
    }
}
