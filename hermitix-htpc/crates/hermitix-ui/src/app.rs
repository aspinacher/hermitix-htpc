//! Application 装配（05-前端实现详设 §9.1）。
//!
//! 选型 #1：`gtk::Application::new(Some(APP_ID), Default::default())`；
//! 选型 #2：adw 仅两用——ThemeController 驱动 StyleManager 明暗，外观设置由
//! preferences::SettingsPage 承载（B-2b 弹窗页内化：登录/设置为内容栈页，
//! 关于并入设置页小节，本壳层不再存在任何模态对话框）。
//! 单例锁（core::single_instance + 47850 唤醒通道）随 hermitix-core 批次接入，
//! 本骨架不做实例互斥。

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Application;
use libadwaita::prelude::ComboRowExt;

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

/// 应用 ID（文档未定值，暂用反向域名；待裁后与打包配置对齐）。
pub const APP_ID: &str = "cn.hermitix.app";

/// 构建 Application 并进入主循环；Profile 配置由 app 组装层加载并注入。
/// 参数随域页接线增长（当前 14 个：外观/状态/保存/服务端/家长控制/登录/
/// media/reader/learn/vision/music/存储/initial_domain/on_save_domain）；bundle 折叠会
/// 切断 main.rs 组装层同构演进，同 lobby 域 allow 范式。
#[allow(clippy::too_many_arguments)]
pub fn launch(
    initial_appearance: Appearance,
    startup_status: Option<String>,
    on_save: impl Fn(Appearance) -> Result<(), String> + 'static,
    server: ServerSettingsContext,
    parental: crate::parental::ParentalSettingsContext,
    login: LoginContext,
    media: Option<MediaPageContext>,
    reader: Option<ReaderPageContext>,
    learn: Option<LearnPageContext>,
    // 2026-12-05 图片域首批：None=渠道未启用图片接线，图片位回落占位骨架。
    vision: Option<crate::vision::VisionPageContext>,
    // 2026-12-05 音乐域首批：None=渠道未启用音乐接线，音乐位回落占位骨架。
    music: Option<crate::music::MusicPageContext>,
    storage: crate::storage_status::StorageStatusContext,
    // Q1 余项：壳层恢复启动落位（None=总览；仅内容域页可恢复）+ 域切换落盘
    // 注入（app 组装层持 ConfigStore；UI 零持有）。
    initial_domain: Option<String>,
    on_save_domain: impl Fn(&str) -> Result<(), String> + 'static,
) -> Result<gtk4::glib::ExitCode, UiError> {
    libadwaita::init().map_err(|err| UiError::InitFailed(err.to_string()))?;

    let app = Application::new(Some(APP_ID), Default::default());
    let themes = crate::theme::ThemeController::new();
    let on_save = Rc::new(on_save);
    // Q1 余项：域切换落盘回调（PageContexts 成束入壳层；别名见 shell::SaveDomainFn）。
    let on_save_domain: crate::shell::SaveDomainFn = Rc::new(on_save_domain);
    app.connect_activate(move |app| {
        themes.apply(initial_appearance);
        let shell = crate::shell::UiShell::build(
            app,
            themes.clone(),
            startup_status.clone(),
            on_save.clone(),
            server.clone(),
            parental.clone(),
            crate::shell::PageContexts {
                login: login.clone(),
                media: media.clone(),
                reader: reader.clone(),
                learn: learn.clone(),
                vision: vision.clone(),
                music: music.clone(),
                storage: storage.clone(),
                on_save_domain: on_save_domain.clone(),
            },
        );
        // Q1 余项：启动落位=上次记录的域页（未记录/未知名回落总览）。
        shell.show_start_page(initial_domain.as_deref());
        attach_actions(app);
        // 钩子须先于 present 注册：GTK4 的 map 信号在首帧呈现时发出。
        attach_smoke_hook(app, &shell);
        shell.window.present();
    });
    // `--profile` 由 core 在 app 入口解析，不再交给 GTK/GApplication 二次解释。
    Ok(app.run_with_args(&[] as &[&str]))
}

/// 应用动作：退出（Ctrl+Q）、外观（Ctrl+,）与日志面板（F12）。
fn attach_actions(app: &Application) {
    app.set_accels_for_action("app.quit", &["<Ctrl>Q"]);
    app.set_accels_for_action("win.preferences", &["<Ctrl>comma"]);
    // 任务 A：日志折叠/展开与状态栏按钮共用 win.toggle-log（shell.rs 注册）。
    app.set_accels_for_action("win.toggle-log", &["F12"]);
    // 任务 B-2：登录/登出入口与 win.login 共用唯一入口（shell.rs 注册）。
    app.set_accels_for_action("win.login", &["<Ctrl>L"]);
    let app_for_quit = app.clone();
    let quit = gtk4::gio::SimpleAction::new("quit", None);
    quit.connect_activate(move |_, _| app_for_quit.quit());
    app.add_action(&quit);
    // B-2b 弹窗页内化：原「关于」模态对话框内容并入设置页「关于」区，
    // app.about 动作整体删除——壳层不再存在任何模态对话框。
}

/// 冒烟钩子：`1`=导航与保存，`verify`=只核对启动恢复，`save-error`=核对外观
/// 保存失败反馈，`domain-fail`=核对域记录落盘失败反馈（Q1 余项；失败 seam 由
/// app 组装层 HERMITIX_UI_SMOKE_FAIL_DOMAIN 注入）。
///
/// B-2b 弹窗页内化口径：win.preferences/win.login 均为切栈页（不再 present 模态
/// 窗）；断言从「窗可见」改为「stack visible child = login/settings」；登录终态
/// 保留在登录页（页内化），成功后以 header 已登录 + 页内登出入口启用断言。
fn attach_smoke_hook(app: &Application, shell: &crate::shell::UiShell) {
    let Ok(smoke_mode) = std::env::var("HERMITIX_UI_SMOKE") else {
        return;
    };
    let stack = shell.stack.clone();
    let window = shell.window.clone();
    let themes = shell.theme.clone();
    let settings = shell.settings.clone();
    let login = shell.login.clone();
    let media = shell.media.clone();
    // 批次 RT-10：学习域页句柄（壳层恒构建；无桥=页内显式未启用反馈）。
    let learn = shell.learn.clone();
    let session_label = shell.session_label.clone();
    let status = shell.status_label.clone();
    let log = shell.log.clone();
    // 图片域首批：页句柄预克隆（connect_map 的 'static 闭包禁借 shell 引用）。
    let vision_page = shell.vision.clone();
    // 音乐域首批：同款预克隆。
    let music_page = shell.music.clone();
    let app = app.clone();
    // 批次 RT-5：阅读器断言链句柄（None=无 book 渠道；reader.rs 钩子面全克隆）。
    let reader = shell.reader.clone();
    let reader_window = shell.reader_window.clone();
    // P-RT-20：阅读器运行期字号同步通道（设置页外观变更 sink；冒烟经此取证
    // 登记态与推达行为——构期快照缺口销项）。
    let reader_scale_sync = shell.reader_scale_sync.clone();
    // 标题栏结构回归：自定义 HeaderBar 必须挂窗口层，内容区不得再出现第二条。
    assert!(window.titlebar().is_some(), "标题栏未挂到窗口层");
    let root = window
        .child()
        .and_downcast::<gtk4::Box>()
        .expect("内容根应为 Box");
    assert_eq!(
        root.observe_children().n_items(),
        2,
        "内容区应仅含 body + statusbar（双标题栏回归）"
    );
    // 布局结构回归（批次 L-1）：root = log_paned + statusbar；log_paned 下
    // body = 侧栏/内容水平 Paned（分隔条拖拽调宽；初始档位与下限接 §5.1 令牌）。
    let log_paned = root
        .first_child()
        .and_downcast::<gtk4::Paned>()
        .expect("日志面板应为垂直 Paned");
    assert_eq!(
        log_paned.orientation(),
        gtk4::Orientation::Vertical,
        "日志/内容分栏应为纵向"
    );
    let body_paned = log_paned
        .first_child()
        .and_downcast::<gtk4::Paned>()
        .expect("侧栏/内容应为水平 Paned（拖拽调宽）");
    assert_eq!(
        body_paned.orientation(),
        gtk4::Orientation::Horizontal,
        "侧栏/内容分栏应为横向（拖拽调宽）"
    );
    assert_eq!(
        body_paned.position(),
        crate::theme::SIDEBAR_WIDTH,
        "侧栏初始宽度应接 §5.1 sidebar240 令牌"
    );
    let side_rail = body_paned.start_child().expect("侧栏应在分栏起始位");
    // width-request 兼作最小宽（GTK4）：即拖拽下限；初始档位由 position 表达。
    assert_eq!(
        side_rail.width_request(),
        crate::theme::SIDEBAR_MIN_WIDTH,
        "侧栏拖拽下限应接 SIDEBAR_MIN_WIDTH 令牌"
    );
    let content_scroll = body_paned.end_child().expect("内容区应在分栏结束位");
    assert_eq!(
        content_scroll.width_request(),
        crate::theme::CONTENT_MIN_WIDTH,
        "内容区最小可用宽应接 CONTENT_MIN_WIDTH 令牌（侧栏拖宽上限）"
    );
    let window_for_map = window.clone();
    window_for_map.connect_map(move |_| {
        if smoke_mode == "verify" {
            let expected = Appearance {
                theme: std::env::var("HERMITIX_SMOKE_EXPECT_THEME")
                    .ok()
                    .and_then(|value| crate::theme::Theme::parse(&value))
                    .expect("verify 模式须提供合法 HERMITIX_SMOKE_EXPECT_THEME"),
                font_scale: std::env::var("HERMITIX_SMOKE_EXPECT_SCALE")
                    .ok()
                    .and_then(|value| crate::theme::FontScale::parse(&value))
                    .expect("verify 模式须提供合法 HERMITIX_SMOKE_EXPECT_SCALE"),
            };
            assert_eq!(themes.current(), expected, "新进程未恢复上一进程保存的外观");
            if let Ok(expected_status) = std::env::var("HERMITIX_SMOKE_EXPECT_STATUS") {
                assert!(
                    status.text().contains(&expected_status),
                    "启动状态未包含预期内容 {expected_status:?}：{}",
                    status.text()
                );
            }
            // 服务端地址恢复（任务 B-1 + B-2b）：win.preferences 切设置栈页，
            // 入口框须回填上一进程保存的地址（栈页壳层即时构建，无需等待构窗）。
            if let Ok(expected_server) = std::env::var("HERMITIX_SMOKE_EXPECT_SERVER") {
                gtk4::gio::prelude::ActionGroupExt::activate_action(
                    &window,
                    "preferences",
                    None,
                );
                assert_eq!(
                    stack.visible_child_name().as_deref(),
                    Some(SETTINGS_ID),
                    "win.preferences 应切到设置栈页"
                );
                assert_eq!(
                    settings.server.url_text(),
                    expected_server,
                    "服务端地址未从配置恢复到设置页入口"
                );
            }
            // Q1 余项：壳层启动落位恢复（last_active_domain；未提供则不断言）。
            if let Ok(expected_domain) = std::env::var("HERMITIX_SMOKE_EXPECT_DOMAIN") {
                assert_eq!(
                    stack.visible_child_name().as_deref(),
                    Some(expected_domain.as_str()),
                    "启动未恢复到上次记录的域页 {expected_domain:?}：{:?}",
                    stack.visible_child_name()
                );
            }
            println!(
                "smoke-ok: 新进程恢复 {} · 字号 {}",
                expected.theme.label(),
                expected.font_scale.label()
            );
            app.quit();
            return;
        }
        for id in [
            HOME_ID, VIDEO_ID, PHOTOS_ID, MUSIC_ID, BOOKS_ID, GAMES_ID, LEARN_ID, LOGIN_ID,
            SETTINGS_ID, HOME_ID,
        ] {
            stack.set_visible_child_name(id);
        }
        // 学习域页回归（批次 RT-10：纯 UI 零 app 桥）——栈页可达 + 无桥显式
        // 未接线反馈（禁假功能）+ inject_loaded 直渲两级清单 + 选中收敛。
        gtk4::gio::prelude::ActionGroupExt::activate_action(
            &window,
            "navigate",
            Some(&LEARN_ID.to_variant()),
        );
        assert_eq!(
            stack.visible_child_name().as_deref(),
            Some(LEARN_ID),
            "win.navigate 未切到学习栈页"
        );
        assert!(
            learn.hint_text().contains("点击「刷新」加载卡组与卡片"),
            "学习页初始 hint 应为刷新引导文案（RT-11 wire 口径）：{}",
            learn.hint_text()
        );
        // RT-11 分流：无桥=刷新显式未接线（同步可断）；有桥=走生产执行器，
        // 异步回合由登录段终态轮询链断言（禁同步块依赖异步回传）。
        if !learn.bridge_enabled() {
            learn.activate_refresh();
            assert!(
                learn.hint_text().contains("未接线"),
                "无桥刷新应显式未接线反馈（禁假功能）：{}",
                learn.hint_text()
            );
        }
        learn.inject_loaded(
            vec![
                DeckItem {
                    id: "d1".into(),
                    name: "英语".into(),
                    card_count: Some(2),
                },
                DeckItem {
                    id: "d2".into(),
                    name: "日语".into(),
                    card_count: Some(1),
                },
            ],
            vec![
                CardItem {
                    id: "k1".into(),
                    deck_id: "d1".into(),
                    front: "abandon".into(),
                    back: "放弃".into(),
                    due_at: Some("2026-12-09T00:00:00.000Z".into()),
                    lapses: Some(1),
                },
                CardItem {
                    id: "k2".into(),
                    deck_id: "d2".into(),
                    front: "わかる".into(),
                    back: "明白".into(),
                    due_at: None,
                    lapses: None,
                },
            ],
        );
        assert_eq!(
            learn.selected_deck(),
            Some("d1".to_string()),
            "载入后应落首个卡组（服务端返回序）"
        );
        assert!(
            learn.hint_text().contains("已加载"),
            "载入后 hint 应确认：{}",
            learn.hint_text()
        );
        learn.activate_select_deck("d2");
        assert_eq!(
            learn.selected_deck(),
            Some("d2".to_string()),
            "选中卡组应本地切换（选中态与请求分发同源）"
        );
        if !learn.bridge_enabled() {
            assert!(
                learn.hint_text().contains("未接线"),
                "无桥选卡组应显式未接线反馈（禁假功能）：{}",
                learn.hint_text()
            );
        }
        // 图片域首批冒烟（2026-12-05）：网格注入 + 解码失败显式反馈 + 查看器
        // 叠层仅在原图可用时展开（None=渠道未启用则整段跳过）。
        if let Some(vision) = vision_page.as_ref() {
            vision.inject_page(
                vec![
                    crate::vision::PhotoItem {
                        id: "p1".into(),
                        taken_at: Some("2026-01-02".into()),
                        favorite: true,
                    },
                    crate::vision::PhotoItem {
                        id: "p2".into(),
                        taken_at: None,
                        favorite: false,
                    },
                ],
                false,
            );
            assert_eq!(vision.tile_count(), 2, "图片网格应渲染两枚磁贴");
            assert!(
                vision.count_text().contains("已加载 2 张"),
                "计数行应报实载数：{}",
                vision.count_text()
            );
            // 缩略图解码失败：显式反馈、磁贴仍在（禁静默裂图）。
            vision.inject_thumb("p1", "D:/no-such-thumb.img");
            assert!(
                vision.feedback_text().contains("缩略图解码失败"),
                "缩略图解码失败必须可见：{}",
                vision.feedback_text()
            );
            assert_eq!(vision.tile_count(), 2, "解码失败不撤磁贴");
            // 详情 → 原图失败路径：查看器不得展开（禁假开图）。
            vision.inject_detail(crate::vision::PhotoDetailView {
                id: "p1".to_string(),
                taken_at: Some("2026-01-02".to_string()),
                dimensions: Some("1920×1080".to_string()),
                format: Some("JPEG".to_string()),
                categories: vec!["旅行".to_string()],
                annotations: 2,
            });
            assert!(vision.viewer_detail_text().contains("1920×1080"));
            vision.inject_original("D:/no-such-original.img");
            assert!(
                !vision.viewer_visible(),
                "原图不可用时查看器不得展开（禁假开图）"
            );
            // 追加页 + 短批终止：第二批 1 条 < limit → exhausted。
            vision.inject_page(
                vec![crate::vision::PhotoItem {
                    id: "p3".into(),
                    taken_at: Some("2025-12-31".into()),
                    favorite: false,
                }],
                true,
            );
            assert_eq!(vision.tile_count(), 3, "追加页应累加磁贴");
            assert!(vision.exhausted(), "短批（1 < 60）应即终止");
            assert!(
                vision.feedback_text().contains("已到达底部"),
                "终止态应可见：{}",
                vision.feedback_text()
            );
            // 浏览模式：相册清单注入 → 行渲染 → 筛选横幅确认态（禁请求即画横幅）。
            vision.inject_albums(vec![
                crate::vision::BrowseRow {
                    id: "a1".into(),
                    name: "旅行".into(),
                    count: Some(12),
                },
                crate::vision::BrowseRow {
                    id: "a2".into(),
                    name: "家庭".into(),
                    count: None,
                },
            ]);
            assert_eq!(
                vision.current_mode(),
                crate::vision::ViewMode::Albums,
                "相册清单就绪应切浏览态"
            );
            assert_eq!(vision.browse_row_count(), 2, "相册应渲染两行");
            assert!(
                vision.browse_title_text().contains("相册"),
                "浏览标题应点名模式：{}",
                vision.browse_title_text()
            );
            assert!(!vision.filter_visible(), "无筛选时横幅应隐藏");
            vision.inject_filter_applied(crate::vision::FilterKind::Album, "a1", "旅行");
            assert!(vision.filter_visible(), "桥确认筛选后横幅才可见（禁假状态）");
            assert!(
                vision.filter_text().contains("旅行"),
                "横幅应显示筛选项：{}",
                vision.filter_text()
            );
            vision.inject_filter_cleared();
            assert!(!vision.filter_visible(), "清除后横幅应隐藏");
            vision.inject_categories(vec![crate::vision::BrowseRow {
                id: "c1".into(),
                name: "风景".into(),
                count: Some(3),
            }]);
            assert_eq!(
                vision.current_mode(),
                crate::vision::ViewMode::Categories,
                "分类清单应切分类浏览态"
            );
            assert_eq!(vision.browse_row_count(), 1, "分类应渲染一行");
            vision.inject_page(Vec::new(), false);
            assert_eq!(
                vision.current_mode(),
                crate::vision::ViewMode::Timeline,
                "新一页（无筛选刷新）应回时间线态"
            );
            // 上传态三态（FileDialog 选路本身需真机交互，冒烟只驱动态机与文案）：
            // 开始 → 态行可见且报「上传中」；失败 → 文案带原因禁静默。
            vision.inject_upload_started("a.jpg");
            assert!(
                vision.upload_status_text().contains("上传中：a.jpg"),
                "上传态行应报进行中：{}",
                vision.upload_status_text()
            );
            vision.inject_upload_failed("a.jpg", "体积超过 50MB 上限");
            assert!(
                vision.upload_status_text().contains("上传失败：a.jpg — 体积超过 50MB 上限"),
                "上传失败必须带原因可见：{}",
                vision.upload_status_text()
            );
            // 删除两步确认（查看器）：第一次=武装不删、第二次才发请求（服务端硬删不可逆）。
            vision.inject_detail(crate::vision::PhotoDetailView {
                id: "p1".to_string(),
                taken_at: Some("2026-01-02".to_string()),
                dimensions: Some("1920×1080".to_string()),
                format: Some("JPEG".to_string()),
                categories: vec!["旅行".to_string()],
                annotations: 2,
            });
            // 先回填一页（前述「回时间线态」断言用的是空页，磁贴已清空）。
            vision.inject_page(
                vec![crate::vision::PhotoItem {
                    id: "p1".into(),
                    taken_at: Some("2026-01-02".into()),
                    favorite: false,
                }],
                false,
            );
            vision.activate_tile(0);
            assert_eq!(
                vision.viewer_photo_id().as_deref(),
                Some("p1"),
                "磁贴点击应登记查看器 id（删除请求的 id 源）"
            );
            vision.activate_viewer_delete();
            assert!(
                vision.delete_button_armed(),
                "第一次点删除=武装，禁直接删（D-VIS-01 不可逆）"
            );
            assert_eq!(vision.delete_button_label(), "再点一次确认删除");
            assert!(
                !vision.viewer_visible(),
                "武装只改按钮文案，禁自行开/关查看器（本段上下文查看器本就未展开）"
            );
            // 回收站：镜像行 + 到期口径 + 还原降级文案原样透传。
            vision.inject_trash(vec![
                crate::vision::TrashRowView {
                    id: "p9".to_string(),
                    deleted_at: Some("2026-12-01T10:00:00Z".to_string()),
                    days_remaining: Some(12),
                    expiring_soon: false,
                },
                crate::vision::TrashRowView {
                    id: "p8".to_string(),
                    deleted_at: Some("2026-11-01T10:00:00Z".to_string()),
                    days_remaining: Some(-1),
                    expiring_soon: true,
                },
            ]);
            assert_eq!(
                vision.current_mode(),
                crate::vision::ViewMode::Trash,
                "回收站清单就绪应切回收站态"
            );
            assert_eq!(vision.browse_row_count(), 3, "两镜像行 + 清理入口行");
            assert!(
                vision.browse_title_text().contains("回收站"),
                "回收站标题应点名模式：{}",
                vision.browse_title_text()
            );
            vision.inject_photo_restored("p9", "服务端原图已随删除销毁，本地还原仅恢复列表元数据；如需原图请重新上传");
            assert!(
                vision.feedback_text().contains("仅恢复列表元数据"),
                "还原降级文案必须原样可见（禁虚假承诺 100% 可恢复）：{}",
                vision.feedback_text()
            );
            vision.inject_purge_done(0);
            assert!(
                vision.feedback_text().contains("无到期镜像需要清理"),
                "零清理也须明示：{}",
                vision.feedback_text()
            );
        }
        // 音乐域首批冒烟（2026-12-05）：曲目列表渲染 + 收藏开关态 + 播放未接线
        // 态行（None=渠道未启用则整段跳过；当前 standard 渠道恒 None=标准占位）。
        if let Some(music) = music_page.as_ref() {
            music.inject_tracks(
                "摇滚",
                vec![
                    crate::music::TrackItem {
                        id: "t1".into(),
                        title: "夜曲".into(),
                        artist_name: Some("周杰伦".into()),
                        album_name: Some("十一月的萧邦".into()),
                        duration_seconds: Some(200),
                        format: "mp3".into(),
                        favorited: false,
                    },
                    crate::music::TrackItem {
                        id: "t2".into(),
                        title: "无名".into(),
                        artist_name: None,
                        album_name: None,
                        duration_seconds: None,
                        format: "flac".into(),
                        favorited: true,
                    },
                ],
            );
            assert_eq!(music.row_count(), 2, "曲目应渲染两行");
            assert!(
                music.count_text().contains("共 2 首"),
                "计数行应报实数：{}",
                music.count_text()
            );
            music.inject_favorite_toggled("t1", true);
            assert!(
                music.feedback_text().contains("已加入收藏"),
                "收藏开关须可见反馈：{}",
                music.feedback_text()
            );
            music.inject_favorites(Vec::new());
            assert_eq!(
                music.row_count(),
                0,
                "空收藏应渲染零行且禁报错"
            );
            assert!(
                music.count_text().contains("收藏为空"),
                "空收藏须明示：{}",
                music.count_text()
            );
            music.inject_failed("搜索", "未登录（请先登录后检索曲库）");
            assert!(
                music.feedback_text().contains("未登录"),
                "失败须带因可见：{}",
                music.feedback_text()
            );
            // drill-down：艺人行点击 → 专辑态 + 面包屑带艺人名（UI 侧路径状态）。
            music.inject_artists(vec![crate::music::ArtistItem {
                id: "a1".into(),
                name: "周杰伦".into(),
            }]);
            assert_eq!(
                music.current_view(),
                crate::music::MusicView::Artists,
                "艺人清单就绪应切艺人员态"
            );
            assert_eq!(music.row_count(), 1, "艺人应渲染一行");
            music.activate_row(0);
            assert!(
                music.breadcrumb().contains("周杰伦"),
                "面包屑应带已选艺人名：{}",
                music.breadcrumb()
            );
            music.inject_albums(vec![crate::music::AlbumItem {
                id: "al1".into(),
                artist_id: "a1".into(),
                name: "十一月的萧邦".into(),
            }]);
            assert_eq!(
                music.current_view(),
                crate::music::MusicView::Albums,
                "专辑清单就绪应切专辑态"
            );
            assert!(
                music.breadcrumb().contains("周杰伦"),
                "专辑态面包屑应保留艺人段：{}",
                music.breadcrumb()
            );
            music.activate_row(0);
            // 专辑态面包屑止于艺人段（专辑段在进入专辑曲目态后展开）。
            assert!(
                music.breadcrumb().ends_with("周杰伦"),
                "专辑态面包屑应止于艺人段：{}",
                music.breadcrumb()
            );
            music.inject_tracks(
                "album:al1",
                vec![crate::music::TrackItem {
                    id: "t9".into(),
                    title: "夜曲".into(),
                    artist_name: Some("周杰伦".into()),
                    album_name: Some("十一月的萧邦".into()),
                    duration_seconds: Some(200),
                    format: "mp3".into(),
                    favorited: false,
                }],
            );
            assert_eq!(
                music.current_view(),
                crate::music::MusicView::AlbumTracks,
                "专辑 drill 曲目应入专辑曲目态（面包屑保留路径）"
            );
            assert_eq!(music.row_count(), 1, "专辑曲目应渲染一行");
            assert!(
                music.breadcrumb().contains("十一月的萧邦"),
                "进入专辑曲目态后面包屑应展开专辑段：{}",
                music.breadcrumb()
            );
        }
        // 新布局导航收口：侧栏与快捷入口共用 win.navigate，action 必须可达。
        gtk4::gio::prelude::ActionGroupExt::activate_action(
            &window,
            "navigate",
            Some(&BOOKS_ID.to_variant()),
        );
        assert_eq!(
            stack.visible_child_name().as_deref(),
            Some(BOOKS_ID),
            "win.navigate action 未切页"
        );
        // 设置页回归（B-2b）：win.preferences 切设置栈页（非弹窗），三主题与
        // 四档字号均实时写回共享控制器。
        gtk4::gio::prelude::ActionGroupExt::activate_action(&window, "preferences", None);
        assert_eq!(
            stack.visible_child_name().as_deref(),
            Some(SETTINGS_ID),
            "win.preferences 未切设置栈页"
        );
        // Q9-b 家长控制区块冒烟（独立模式 parental；校验回调的未接线显式失败
        // 由单测覆盖，本模式经 HERMITIX_UI_SMOKE_PIN seam 走通解锁→四键→保存
        // →重锁全链——seam 仅冒烟注入，不是用户可见绕过通道）。
        if smoke_mode == "parental" {
            let parental = settings.parental.clone();
            assert!(parental.locked(), "家长控制区块进设置页应默认锁定");
            // 客户端 PIN 校验先行：非法长度不触回调、保持锁定
            parental.set_pin("12");
            parental.activate_unlock();
            assert!(parental.locked(), "非法 PIN 不得解锁");
            assert!(
                parental.feedback_text().contains("4-6 位"),
                "PIN 长度校验应可见：{}",
                parental.feedback_text()
            );
            // 合法 PIN → seam 放行（生产态回调未接线=显式失败）
            parental.set_pin("123456");
            parental.activate_unlock();
            assert!(!parental.locked(), "冒烟 seam 应放行解锁");
            assert!(
                parental.feedback_text().contains("已解锁"),
                "解锁反馈应可见：{}",
                parental.feedback_text()
            );
            // 四键经真实信号路径入状态机（widget → notify/changed → section）
            parental.set_enabled(true);
            parental.set_daily_limit(90);
            parental.set_weekend_start(660);
            parental.set_weekend_end(1200);
            assert!(parental.enabled(), "总开关未拨动");
            assert_eq!(parental.daily_limit(), 90, "每日限额旋钮未入状态机");
            assert_eq!(parental.weekend_start(), 660, "周末时段起未入状态机");
            assert_eq!(parental.weekend_end(), 1200, "周末时段止未入状态机");
            parental.activate_save();
            assert!(
                parental.feedback_text().contains("已保存"),
                "保存反馈应可见：{}",
                parental.feedback_text()
            );
            assert!(
                parental.entry_subtitle().contains("已解锁"),
                "保存后仍处解锁会话态：{}",
                parental.entry_subtitle()
            );
            assert!(
                parental.entry_subtitle().contains("90 分钟（1 小时 30 分钟）"),
                "入口行应展示保存后的生效值：{}",
                parental.entry_subtitle()
            );
            parental.activate_lock();
            assert!(parental.locked(), "重新锁定应收口");
            assert!(
                parental.feedback_text().contains("重新锁定"),
                "重锁反馈应可见：{}",
                parental.feedback_text()
            );
            assert!(
                parental.entry_subtitle().contains("需 PIN 进入"),
                "保存成功后入口行应从首进引导转显式配置态：{}",
                parental.entry_subtitle()
            );
            println!("smoke-ok: 家长控制区块（锁定/校验/四键/保存/重锁）校验通过，自退");
            app.quit();
            return;
        }
        if smoke_mode == "save-error" {
            let next = if themes.current().theme == crate::theme::Theme::Light {
                0
            } else {
                1
            };
            settings.theme_row.set_selected(next);
            assert!(
                status.text().contains("仅本次生效"),
                "保存失败时不得假报成功"
            );
            assert!(status.text().contains("保存失败"), "保存失败必须可见");
            gtk4::gio::prelude::ActionGroupExt::activate_action(
                &window,
                "navigate",
                Some(&HOME_ID.to_variant()),
            );
            println!("smoke-ok: 保存失败反馈校验通过，自退");
            app.quit();
            return;
        }
        if smoke_mode == "domain-fail" {
            // Q1 余项：域切换落盘失败必须可见（日志面板 Warn 行），禁假报成功。
            // 失败由 app 组装层 seam HERMITIX_UI_SMOKE_FAIL_DOMAIN 注入（回调返
            // Err），导航经 win.navigate 真实调用 save_domain_for_nav；壳层不因
            // 落盘失败阻断导航本身（切页与记录解耦），但失败必须入日志。
            gtk4::gio::prelude::ActionGroupExt::activate_action(
                &window,
                "navigate",
                Some(&VIDEO_ID.to_variant()),
            );
            assert_eq!(
                stack.visible_child_name().as_deref(),
                Some(VIDEO_ID),
                "落盘失败不阻断导航本身：win.navigate 应切到视频栈页"
            );
            let failure_lines: Vec<String> = log
                .lines_text()
                .into_iter()
                .filter(|line| line.contains("域记录落盘失败"))
                .collect();
            assert!(
                !failure_lines.is_empty(),
                "域记录落盘失败必须写入日志面板（禁静默吞错）"
            );
            assert!(
                failure_lines
                    .iter()
                    .any(|line| line.contains(VIDEO_ID)),
                "失败行应点名具体域页（定位用）：{failure_lines:?}"
            );
            println!("smoke-ok: 域记录落盘失败反馈校验通过，自退");
            app.quit();
            return;
        }
        for (index, theme) in crate::theme::Theme::ALL.into_iter().enumerate() {
            settings.theme_row.set_selected(index as u32);
            assert_eq!(themes.current().theme, theme, "主题选择未实时生效");
        }
        for (index, font_scale) in crate::theme::FontScale::ALL.into_iter().enumerate() {
            settings.font_scale_row.set_selected(index as u32);
            assert_eq!(
                themes.current().font_scale,
                font_scale,
                "字号选择未实时生效"
            );
        }
        assert!(status.text().contains("已保存"), "外观变更后未确认写盘成功");
        // 日志面板回归（任务 A）：默认折叠 → win.toggle-log 展开（按钮文字同步）
        // → 再次折叠；全程日志行只增不减，位置记忆不涉断言（拖拽行为随人工验收）。
        assert!(!log.is_expanded(), "日志面板应默认折叠");
        assert!(
            log.toggle_label_text().contains('▾'),
            "折叠态按钮文字未指向展开：{}",
            log.toggle_label_text()
        );
        assert!(log.line_count() > 0, "壳层启动未写任何日志");
        gtk4::gio::prelude::ActionGroupExt::activate_action(&window, "toggle-log", None);
        assert!(log.is_expanded(), "win.toggle-log 未展开日志面板");
        assert!(
            log.toggle_label_text().contains('▴'),
            "展开态按钮文字未切换为收起图标：{}",
            log.toggle_label_text()
        );
        let lines_when_expanded = log.line_count();
        assert!(lines_when_expanded > 1, "交互事件未写日志");
        gtk4::gio::prelude::ActionGroupExt::activate_action(&window, "toggle-log", None);
        assert!(!log.is_expanded(), "win.toggle-log 未再次折叠日志面板");
        assert_eq!(
            lines_when_expanded,
            log.line_count(),
            "折叠不得丢弃已记录日志行"
        );
        // 服务端设置回归（任务 B-1）：入口保存规范化落盘（状态行 + 状态栏双反馈）、
        // 清除回到未配置文案、测试连接落最终结论（环境相关，只断言结论形态）。
        settings.server.url_entry.set_text("192.168.1.10");
        settings.server.activate_save();
        assert!(
            settings
                .server
                .status_text()
                .contains("已保存：http://192.168.1.10:47850"),
            "保存未按规范化口径反馈：{}",
            settings.server.status_text()
        );
        assert!(
            status.text().contains("服务端地址已保存"),
            "保存未回写状态栏：{}",
            status.text()
        );
        assert_eq!(settings.server.url_text(), "http://192.168.1.10:47850");
        settings.server.url_entry.set_text("");
        settings.server.activate_save();
        assert!(
            settings.server.status_text().contains("已清除"),
            "清除未反馈：{}",
            settings.server.status_text()
        );
        settings.server.url_entry.set_text("127.0.0.1");
        settings.server.activate_test();
        assert!(
            settings
                .server
                .status_text()
                .contains("连接失败")
                || settings.server.status_text().contains("连接成功"),
            "测试连接未落结论：{}",
            settings.server.status_text()
        );
        // 复位到一个已保存地址：供 verify 模式跨进程恢复断言。
        settings.server.url_entry.set_text("192.168.1.10");
        settings.server.activate_save();
        assert!(
            settings
                .server
                .status_text()
                .contains("已保存：http://192.168.1.10:47850"),
            "复位保存未反馈：{}",
            settings.server.status_text()
        );
        // 登录页回归（任务 B-2 + B-2b + B-3）：win.login 切登录栈页（未登录态）；
        // 服务端发现区先于表单段收敛（build 自动发现有界收敛→直灌候选→下拉选定
        // 即保存→手动连接归一化，header 同步）；空表单客户端校验拦截（不触桥）；
        // 填表提交进入忙态，结果经异步桥回合。登录页为栈页：终态停留在登录页。
        let run_login_checks = {
            let stack = stack.clone();
            let login = login.clone();
            let session_label = session_label.clone();
            let app = app.clone();
            let window = window.clone();
            let reader = reader.clone();
            let reader_window = reader_window.clone();
            // P-RT-20：字号同步通道同族预克隆（reader 句柄同思路，Fn 保持）。
            let reader_scale_sync = reader_scale_sync.clone();
            // RT-11：学习页句柄预克隆（learn 已被 164 map 巨闭包借用；此处
            // clone 出本闭包可 own 的独立句柄——429-435 reader 同款预克隆
            // 范式，Fn 保持）。
            let learn_for_terminal_outer = learn.clone();
            move || {
                gtk4::gio::prelude::ActionGroupExt::activate_action(
                    &window,
                    "login",
                    None,
                );
                assert_eq!(
                    stack.visible_child_name().as_deref(),
                    Some(LOGIN_ID),
                    "win.login 未切登录栈页"
                );
                // 发现区先行收敛 + 三段断言（禁与 400ms 真浏览回合竞态）：
                // 阶段 0=等 build 自动发现忙态解除后直灌候选并断言；阶段 1=表单
                // 校验/提交；阶段 2=异步桥终态轮询。
                let login_for_poll = login.clone();
                let session_for_poll = session_label.clone();
                let stack_for_poll = stack.clone();
                let app_for_login = app.clone();
                // RT-5：轮询闭包按值捕获句柄（Fn 保持，外层可经 Rc 复用）；
                // 预克隆 reader 三件，避免终态调用把 reader/reader_window/window
                // 拖进 FnOnce（E0507 同族：非 Copy 捕获即升格 FnOnce）。
                let reader_for_poll = reader.clone();
                let reader_window_for_poll = reader_window.clone();
                // P-RT-20：同步通道按值克隆（polling 闭包按值捕获族）。
                let reader_scale_sync_for_poll = reader_scale_sync.clone();
                let window_for_poll = window.clone();
                // RT-11：学习页句柄在本闭包体内再克隆为局部（461 轮询闭包
                // 体内禁直接引用外层 captured 变量——否则外层闭包升格
                // FnOnce（J1/E0507 同族）；clone 后段内只持局部（J2 范式，
                // 与 reader 三件同思路）。
                let learn_for_terminal = learn_for_terminal_outer.clone();
                let step = Rc::new(std::cell::Cell::new(0u32));
                let attempts = Rc::new(std::cell::Cell::new(0u32));
                gtk4::glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
                    match step.get() {
                        0 => {
                            // B-3：等 build 自动发现回合有界收敛（冒烟 400ms 真浏览
                            // 窗口）后直灌候选——Ready 迟到会覆盖直灌值，故先等忙态。
                            if login_for_poll.discover_busy() {
                                let seen = attempts.get() + 1;
                                attempts.set(seen);
                                if seen > 50 {
                                    panic!("服务端发现回合 10s 未收敛（冒烟不应等待真广播）");
                                }
                                return gtk4::glib::ControlFlow::Continue;
                            }
                            login_for_poll.inject_discovery(vec![
                                hermitix_net::discovery::DiscoveredServer::new(
                                    "http://192.168.1.20:47850",
                                    hermitix_net::discovery::DiscoverySource::Mdns,
                                ),
                                hermitix_net::discovery::DiscoveredServer::new(
                                    "http://192.168.1.30:47850",
                                    hermitix_net::discovery::DiscoverySource::Mdns,
                                ),
                            ]);
                            assert_eq!(
                                login_for_poll.server_options().len(),
                                2,
                                "发现区应渲染两个候选行"
                            );
                            assert!(
                                login_for_poll.selected_server().is_none(),
                                "占位行不应当选"
                            );
                            assert!(
                                login_for_poll
                                    .server_feedback_text()
                                    .contains("发现 2 个"),
                                "直灌候选反馈应为计数：{}",
                                login_for_poll.server_feedback_text()
                            );
                            // 下拉选定即保存（on_select 归一化落盘 + 全链路同步）。
                            login_for_poll.activate_select_server(1);
                            assert_eq!(
                                login_for_poll.selected_server().as_deref(),
                                Some("http://192.168.1.30:47850"),
                                "第二行应对应第二个候选"
                            );
                            assert!(
                                login_for_poll
                                    .server_feedback_text()
                                    .contains("已连接并保存：http://192.168.1.30:47850"),
                                "下拉选定应落盘并反馈：{}",
                                login_for_poll.server_feedback_text()
                            );
                            assert!(
                                login_for_poll
                                    .server_display_text()
                                    .contains("http://192.168.1.30:47850"),
                                "账号卡服务端行应同步：{}",
                                login_for_poll.server_display_text()
                            );
                            assert!(
                                session_for_poll.text().contains("http://192.168.1.30:47850"),
                                "header 会话标签应同步服务端地址：{}",
                                session_for_poll.text()
                            );
                            // 手动连接：normalize 补 http+47850 口径（同设置页）。
                            login_for_poll.set_manual_server("nas.lan");
                            login_for_poll.activate_connect();
                            assert!(
                                login_for_poll
                                    .server_feedback_text()
                                    .contains("已连接并保存：http://nas.lan:47850"),
                                "手动连接应归一化并落盘：{}",
                                login_for_poll.server_feedback_text()
                            );
                            step.set(1);
                            return gtk4::glib::ControlFlow::Continue;
                        }
                        1 => {
                            assert_eq!(login_for_poll.username_text(), "", "登录框初值应为空");
                            login_for_poll.activate_submit();
                            assert!(
                                login_for_poll
                                    .feedback_text()
                                    .contains("用户名或密码不能为空"),
                                "空表单未被客户端校验拦截：{}",
                                login_for_poll.feedback_text()
                            );
                            assert!(!login_for_poll.submit_busy(), "校验失败不应进入忙态");
                            login_for_poll.set_credentials("smoke-user", "smoke-password");
                            login_for_poll.activate_submit();
                            assert!(login_for_poll.submit_busy(), "提交后应进入忙态");
                            assert!(
                                login_for_poll.feedback_text().contains("登录中"),
                                "提交未提示进行中：{}",
                                login_for_poll.feedback_text()
                            );
                            step.set(2);
                            return gtk4::glib::ControlFlow::Continue;
                        }
                        _ => {}
                    }
                    let failure = login_for_poll.feedback_text().contains("登录失败");
                    let logged_in = session_for_poll.text().contains("已登录");
                    if failure || logged_in {
                        assert!(!login_for_poll.submit_busy(), "终态未解除忙态");
                        assert_eq!(
                            stack_for_poll.visible_child_name().as_deref(),
                            Some(LOGIN_ID),
                            "登录栈页：终态应停留在登录页（页内化，不再自动收起）"
                        );
                        if logged_in {
                            assert!(
                                login_for_poll.logout_enabled(),
                                "登录成功后页内登出入口未启用"
                            );
                            assert!(
                                login_for_poll.summary_text().contains("已登录"),
                                "页内会话摘要未更新"
                            );
                        }
                        // RT-5：阅读器断言链（同步段执行；完成即隐藏沉浸窗）。
                        run_reader_checks(
                            reader_for_poll.as_ref(),
                            reader_window_for_poll.as_ref(),
                            Some(&reader_scale_sync_for_poll),
                            &window_for_poll,
                        );
                                                // RT-11：学习域桥接线态——有桥（learn 特征渠道）经轮询链
                        // 断言生产执行器失败路径：服务端已由发现区手动连接落盘
                        // （nas.lan）而冒烟无真实服务端、会话未建立→「未登录」
                        // 显式失败回传 hint（无网络往返的确定性路径）；无桥态
                        // 断言已在同步段收口，此处直退。
                        if learn_for_terminal.bridge_enabled() {
                            let learn_for_fire = learn_for_terminal.clone();
                            gtk4::glib::timeout_add_local_once(
                                std::time::Duration::from_millis(50),
                                move || {
                                    learn_for_fire.activate_refresh();
                                },
                            );
                            let learn_for_poll = learn_for_terminal.clone();
                            let learn_attempts = Rc::new(std::cell::Cell::new(0u32));
                            let app_for_learn = app_for_login.clone();
                            gtk4::glib::timeout_add_local(
                                std::time::Duration::from_millis(200),
                                move || {
                                    if learn_for_poll.hint_text().contains("未登录") {
assert_eq!(
                                        learn_for_poll.selected_deck(),
                                        Some("d2".to_string()),
                                        "失败回合不得改写选中态（同步段遗留 d2 应保持）：{:?}",
                                        learn_for_poll.selected_deck()
                                    );
                                        println!(
                                            "smoke-ok: 学习域桥（未登录→显式失败回传 hint）校验通过，自退"
                                        );
                                        app_for_learn.quit();
                                        return gtk4::glib::ControlFlow::Break;
                                    }
                                    let seen = learn_attempts.get() + 1;
                                    learn_attempts.set(seen);
                                    if seen > 100 {
                                        panic!("学习域桥 20s 未回传结果");
                                    }
                                    gtk4::glib::ControlFlow::Continue
                                },
                            );
                            return gtk4::glib::ControlFlow::Continue;
                        }
                        println!(
                            "smoke-ok: 页面导航（含登录/设置栈页）+ 设置动作 + 三主题四档字号保存 + 日志面板折叠/展开 + 服务端地址设置 + 视频域页（分类树渲染/统计卡渲染/行内新建拦截/勾选计数/批量删除两步确认/刷新与批量归类桥失败路径）+ 阅读器（inject_loaded 直渲/翻页边界沉默/边缘点击与工具栏/面板互斥单开/夜间可逆/四旋钮钳制/书签未登录态拒绝/TTS 三态切换链/媒体键翻页与 TTS 段导航）+ 学习域页（栈页可达/无桥显式未接线/inject_loaded 直渲/选中收敛）+ 登录页表单/校验/异步桥 + 服务端发现区（自动发现有界收敛/直灌候选渲染/下拉选定即保存与链路同步/手动连接归一化）校验通过，自退"
                        );
                        app_for_login.quit();
                        return gtk4::glib::ControlFlow::Break;
                    }
                    let seen = attempts.get() + 1;
                    attempts.set(seen);
                    if seen > 100 {
                        panic!("登录异步桥 20s 未回传结果");
                    }
                    gtk4::glib::ControlFlow::Continue
                });
            }
        };
        // 视频域页回归（批次 C-1：分类管理 UI 闭环）——先于登录段执行：
        // 冒烟注入 Loaded 驱动渲染，清除服务端地址后刷新/批量归类走桥失败路径
        // （禁假功能：无服务端不假装成功）；完成后接力登录段。
        if let Some(media) = &media {
            // borrow：map 回调为 Fn（可重复触发），不得移出捕获变量。
            let media = media.clone();
            settings.server.url_entry.set_text("");
            settings.server.activate_save();
            media.inject_loaded(
                vec![
                    CategoryRow {
                        id: "c1".into(),
                        name: "动作片".into(),
                        depth: 0,
                        item_count: Some(2),
                    },
                    CategoryRow {
                        id: "c2".into(),
                        name: "冒险".into(),
                        depth: 1,
                        item_count: Some(1),
                    },
                    CategoryRow {
                        id: "c3".into(),
                        name: "纪录片".into(),
                        depth: 0,
                        item_count: Some(0),
                    },
                ],
                vec![
                    MediaCardItem {
                        id: "m1".into(),
                        title: "搏击俱乐部".into(),
                        category_id: Some("c1".into()),
                        category_name: Some("动作片".into()),
                        watched: false,
                    },
                    MediaCardItem {
                        id: "m2".into(),
                        title: "千与千寻".into(),
                        category_id: Some("c2".into()),
                        category_name: Some("冒险".into()),
                        watched: true,
                    },
                ],
                // C-2：注入一行命中统计 + 一行未缓存回落（统计卡渲染取证）。
                vec![
                    StatRow {
                        media_id: "m1".into(),
                        title: "搏击俱乐部".into(),
                        play_count: 3,
                        last_played_at: Some("2026-12-01T10:00:00".into()),
                        cached: true,
                    },
                    StatRow {
                        media_id: "mX".into(),
                        title: "mX".into(),
                        play_count: 1,
                        last_played_at: None,
                        cached: false,
                    },
                ],
            );
            assert_eq!(media.tree_row_count(), 4, "「全部」+ 3 分类");
            assert_eq!(media.card_count(), 2);
            assert_eq!(media.selected_text(), "已选 0 / 共 2 项");
            assert_eq!(media.stat_count(), 2, "统计卡应渲染注入的两行");
            assert!(
                media.stats_count_text().contains('2'),
                "统计计数文案应含行数：{}",
                media.stats_count_text()
            );
            media.activate_new_root();
            assert!(media.new_row_visible(), "行内新建行应展开（D-C-07 页内化）");
            media.set_new_name("");
            media.activate_new_confirm();
            assert!(
                media.feedback_text().contains("分类名称不能为空"),
                "空名应被客户端校验拦截：{}",
                media.feedback_text()
            );
            // 2026-12-04 右键菜单改版回归：取消 = 界面回到打开前状态
            //（行收起 + parent 挂起态复位）。activate_new_root 现经
            // open_new_row(None) 收口（右键菜单项同源），冒烟语义不变。
            media.cancel_new_row();
            assert!(
                !media.new_row_visible(),
                "取消应收起行内编辑——右键改版后界面复归（用户口径）"
            );
            media.toggle_card(0);
            assert_eq!(media.selected_text(), "已选 1 / 共 2 项");
            // 批量删除两步确认（C-2 + D-C-07）：首击翻「确认？」，二击才发请求。
            media.activate_delete();
            assert_eq!(
                media.delete_button_label(),
                "确认？",
                "批量删除应两步确认（D-C-07 页内化）"
            );
            media.activate_delete();
            assert_eq!(
                media.delete_button_label(),
                "批量删除",
                "二击后按钮复位（DeleteItems 请求已发出，无服务端将显式失败）"
            );
            // 刷新经一次性定时器接力（禁同回调连续两次投递 bounded(1) 通道——
            // send_blocking 满槽会阻塞主循环，与 receiver future 互锁）。
            let media_for_refresh = media.clone();
            gtk4::glib::timeout_add_local_once(
                std::time::Duration::from_millis(50),
                move || {
                    media_for_refresh.activate_refresh();
                },
            );
            let media_for_poll = media.clone();
            let step = Rc::new(std::cell::Cell::new(0u32));
            let attempts = Rc::new(std::cell::Cell::new(0u32));
            let run_login = Rc::new(run_login_checks);
            gtk4::glib::timeout_add_local(std::time::Duration::from_millis(200), move || {
                let failure = media_for_poll.feedback_text().contains("失败");
                match step.get() {
                    0 if failure => {
                        media_for_poll.activate_assign();
                        step.set(1);
                    }
                    1 if failure => {
                        run_login();
                        return gtk4::glib::ControlFlow::Break;
                    }
                    _ => {}
                }
                let seen = attempts.get() + 1;
                attempts.set(seen);
                if seen > 100 {
                    panic!("视频域页异步桥 20s 未回传结果");
                }
                gtk4::glib::ControlFlow::Continue
            });
        } else {
            run_login_checks();
        }
    });
}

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
fn run_reader_checks(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_is_reverse_dns_ascii() {
        assert_eq!(APP_ID, "cn.hermitix.app");
        assert!(APP_ID
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.'));
    }
}
