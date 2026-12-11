//! 壳层装配器族（rule-22 拆分：自 shell.rs 迁入；闭包从 &UiShell 参数捕获）。

use super::select_view::{resolve_nav_target, select_view, NavTarget};
use super::{SaveDomainFn, UiShell};
use crate::log_panel::LogLevel;
use crate::mini_bar::{MiniBar, MiniBarState};
use crate::music::MusicPage;
use crate::pages::{LOGIN_ID, SETTINGS_ID};
// ㊿+15轮：图标栏折叠态需要 id → 显示名（首字字形与 tooltip 全名）。
use crate::pages::nav_label_for;

use crate::server_settings::{ProbeServerFn, SaveServerFn, ServerSettingsContext};
use gtk4::prelude::*;
use gtk4::{
    gio::SimpleAction, Align, Button, Entry, Label, Orientation, Paned, PolicyType, ScrolledWindow,
    Stack, StackTransitionType,
};
use std::rc::Rc;

pub(super) fn build_navigate_action(
    shell: &UiShell,
    on_save_domain: SaveDomainFn,
    on_save_route: crate::shell::SaveRouteFn,
) -> SimpleAction {
    // —— 窗口级导航 action：导航按钮与总览快捷入口共用同一收口 ——
    let navigate = SimpleAction::new("navigate", Some(gtk4::glib::VariantTy::STRING));
    let stack_for_action = shell.stack.clone();
    let buttons_for_action: Vec<(String, Button)> = shell
        .nav_buttons
        .iter()
        .map(|(id, btn)| (id.to_string(), btn.clone()))
        .collect();
    // 导航日志与状态回写：id→页面显示名按注册表对账（pages::PAGES 单一事实源）。
    let page_labels: Vec<(String, String)> = crate::pages::PAGES
        .iter()
        .map(|(id, label)| (id.to_string(), label.to_string()))
        .collect();
    let log_for_nav = shell.log.clone();
    let status_for_nav = shell.status_label.clone();
    let save_domain_for_nav = on_save_domain.clone();
    let save_route_for_nav = on_save_route.clone();
    let domain_routes_for_nav = shell.domain_routes.clone();
    let domain_stacks_for_nav = shell.domain_stacks.clone();
    let current_route_for_nav = shell.current_route.clone();
    navigate.connect_activate(move |_, param| {
        let id = param.and_then(|p| p.str()).unwrap_or_default();
        // ⑩轮（补篇九）：导航**二分**——命中域路由表 → 切该域的域内栈页；
        // 否则按域页 id → 切域级栈；未知名 → 不切页（禁回落猜路由）。
        let domain_ids: Vec<&'static str> = crate::pages::domain_ids();
        match resolve_nav_target(id, &domain_routes_for_nav, &domain_ids) {
            NavTarget::InDomain(domain, route_id) => {
                // 切域级栈到该域 + 切该域的域内栈到目标路由。
                select_view(&stack_for_action, &buttons_for_action, domain);
                if let Some((_, domain_stack)) =
                    domain_stacks_for_nav.iter().find(|(d, _)| *d == domain)
                {
                    domain_stack.set_visible_child_name(route_id);
                }
                *current_route_for_nav.borrow_mut() = Some(route_id.to_string());
                log_for_nav.append(LogLevel::Info, &format!("导航：域内路由 {route_id}"));
                status_for_nav.set_text(&format!("当前：{route_id}"));
                // 域内路由落盘（⑩轮）：与域落盘**两个事实**，互不影响；
                // 失败只记 Warn，**不打断导航**（与域落盘失败口径一致）。
                if let Err(error) = save_route_for_nav(route_id) {
                    log_for_nav.append(
                        LogLevel::Warn,
                        &format!("路由记录落盘失败（{route_id}）：{error}"),
                    );
                }
            }
            NavTarget::Domain(domain) => {
                select_view(&stack_for_action, &buttons_for_action, domain);
                *current_route_for_nav.borrow_mut() = None;
                if let Some((_, label)) = page_labels.iter().find(|(page_id, _)| page_id == id) {
                    log_for_nav.append(LogLevel::Info, &format!("导航：{label}（{id}）"));
                    status_for_nav.set_text(&format!("当前：{label}"));
                }
                // Q1 余项：域切换落盘。只有内容域页记录（resolve_start_domain 收编
                // 的才回显原 id；登录/设置等系统页不记录、不恢复）——恢复语义
                // 「开机即回原域」（05 §首域激活顺序，kiosk SC-12 步 1）。
                if crate::pages::resolve_start_domain(Some(id)) == id {
                    if let Err(error) = save_domain_for_nav(id) {
                        log_for_nav
                            .append(LogLevel::Warn, &format!("域记录落盘失败（{id}）：{error}"));
                    }
                }
            }
            NavTarget::System(system_id) => {
                // ㊿+13轮：系统页（登录/设置）切栈页；**不落盘**（Q1 口径：系统页不记录域名）。
                select_view(&stack_for_action, &buttons_for_action, system_id);
                *current_route_for_nav.borrow_mut() = None;
                if let Some((_, label)) =
                    page_labels.iter().find(|(page_id, _)| page_id == system_id)
                {
                    log_for_nav.append(LogLevel::Info, &format!("导航：{label}（{system_id}）"));
                    status_for_nav.set_text(&format!("当前：{label}"));
                }
            }
            NavTarget::Unknown => {
                log_for_nav.append(LogLevel::Warn, &format!("导航目标未知名（{id}）：已忽略"));
            }
        }
    });
    shell.window.add_action(&navigate);
    navigate
}

pub(super) fn build_nav_rail_and_content(
) -> (gtk4::Box, Vec<(&'static str, Button)>, Stack, gtk4::Paned) {
    // —— NavRail（总览/媒体库五域/学习；可通过 HeaderBar 侧栏键收起）——
    // 2026-12-04 改版：三段式（品牌行 → 导航分区 → 底部系统区）取代旧四组平铺。
    let rail = gtk4::Box::new(Orientation::Vertical, 0);
    rail.add_css_class("hermitix-sidebar");
    // 批次 L-1：width-request 兼作最小宽（Paned min-position 只读派生，经子级
    // 最小尺寸收敛）= 拖拽下限；初始档位由 body Paned position 单独表达。
    rail.set_width_request(crate::theme::SIDEBAR_MIN_WIDTH);
    rail.set_valign(Align::Fill);

    // 品牌行：侧栏标识锚点（原首屏被「总览」组标签占据，识别度弱）。
    let brand = Label::new(Some("Hermitix"));
    brand.set_halign(Align::Start);
    brand.add_css_class("hermitix-brand");
    rail.append(&brand);

    let mut nav_buttons = Vec::new();
    for section in crate::pages::nav_sections() {
        if let Some(text) = section.label {
            let group_label = Label::new(Some(text));
            group_label.set_halign(Align::Start);
            group_label.add_css_class("hermitix-nav-label");
            rail.append(&group_label);
        }
        for (id, label) in section.items {
            let btn = Button::builder()
                .label(*label)
                .action_name("win.navigate")
                .action_target(&id.to_variant())
                .build();
            btn.set_halign(Align::Fill);
            btn.add_css_class("hermitix-nav-item");
            rail.append(&btn);
            nav_buttons.push((*id, btn));
        }
    }

    // 底部系统区（登录/设置）：spacer 压底 + 分隔线 + foot 样式按钮——
    // 账号/设置入口与内容导航同动作不同权重，防混排在视觉上同级。
    let nav_spacer = gtk4::Box::new(Orientation::Vertical, 0);
    nav_spacer.set_vexpand(true);
    rail.append(&nav_spacer);
    let nav_sep = gtk4::Separator::new(Orientation::Horizontal);
    nav_sep.add_css_class("hermitix-nav-sep");
    rail.append(&nav_sep);
    for (id, label) in crate::pages::nav_system_entries() {
        let btn = Button::builder()
            .label(*label)
            .action_name("win.navigate")
            .action_target(&id.to_variant())
            .build();
        btn.set_halign(Align::Fill);
        btn.add_css_class("hermitix-nav-item");
        btn.add_css_class("hermitix-nav-foot");
        rail.append(&btn);
        nav_buttons.push((*id, btn));
    }

    // —— Content：Stack 承载各域 DomainHost（切域不白屏：不销毁子页）——
    let stack = Stack::new();
    stack.set_transition_type(StackTransitionType::Crossfade);
    stack.set_vexpand(true);
    stack.set_hexpand(true);

    // —— Content：ScrolledWindow 承载 Stack（内容区最小可用宽=侧栏拖宽上限）——
    let scroll = ScrolledWindow::new();
    scroll.set_hscrollbar_policy(PolicyType::Never);
    scroll.set_child(Some(&stack));
    scroll.set_vexpand(true);
    scroll.set_hexpand(true);
    // 内容区最小宽（width-request 兼作最小宽）：侧栏拖宽上限随之收敛。
    scroll.set_width_request(crate::theme::CONTENT_MIN_WIDTH);

    // —— body：NavRail + Content 水平 Paned（批次 L-1：分隔条拖拽调宽；
    // 先于 HeaderBar 目录钮构造——收起/展开闭包须持有本 Paned 回位）——
    let body = Paned::new(Orientation::Horizontal);
    body.add_css_class("hermitix-body-paned");
    body.set_position(crate::theme::SIDEBAR_WIDTH);
    // 2026-07-11（Q-P53）：**禁 start child 被压缩**（Paned 默认 shrink=true → 窗口变窄时
    // 侧栏被压到 width-request 之下 → 实测 ~100px，菜单挤成一列）。固定为 false 后侧栏宽度
    // 只受「拖拽」与「SIDEBAR_MIN_WIDTH」约束，比例稳定。
    body.set_shrink_start_child(false);
    // 窗口缩放由内容区吸收：侧栏保持用户拖出的宽度，不随窗口伸缩。
    body.set_resize_start_child(false);
    body.set_resize_end_child(true);
    // 拖拽手柄加宽（视觉分离提示 + 易抓取），分隔条样式见 theme::css。
    body.set_wide_handle(true);
    body.set_vexpand(true);
    body.set_hexpand(true);
    body.set_start_child(Some(&rail));
    body.set_end_child(Some(&scroll));
    (rail, nav_buttons, stack, body)
}

pub(super) fn build_headerbar(
    shell: &UiShell,
    rail: gtk4::Box,
    body: gtk4::Paned,
    nav_buttons: Vec<(&'static str, Button)>,
    server: &ServerSettingsContext,
) -> gtk4::HeaderBar {
    // —— HeaderBar（窗口 layer，三段式工具条）——
    let header = gtk4::HeaderBar::new();
    header.add_css_class("hermitix-header");
    // 侧栏收起键（2026-12-04 改版）：原裸文案「目录」表意不清（用户反馈没看懂），
    // 改通用三横线 glyph + 明确 tooltip；功能不变（收起/展开 NavRail）。
    let toggle = Button::with_label("☰");
    toggle.set_tooltip_text(Some("收起 / 展开侧栏"));
    toggle.add_css_class("hermitix-btn-ghost");
    let rail_for_toggle = rail.clone();
    let paned_for_toggle = body.clone();
    let rail_log = shell.log.clone();
    let nav_for_toggle = nav_buttons;
    toggle.connect_clicked(move |_| {
        // ㊿+15轮（调研库清单⑧）：侧栏**折叠为图标栏**（64px + 首字 + tooltip 全名），
        // 而非此前「完全隐藏」——隐藏会丢掉导航位置感，且展开后 Paned 位置需回档。
        let collapsed = paned_for_toggle.position() > crate::theme::SIDEBAR_COLLAPSED_WIDTH;
        let target = if collapsed {
            crate::theme::SIDEBAR_COLLAPSED_WIDTH
        } else {
            crate::theme::SIDEBAR_WIDTH
        };
        paned_for_toggle.set_position(target);
        // 侧栏本体最小宽同步（否则 child min 会把 Paned 位置顶回）。
        rail_for_toggle.set_width_request(target);
        // 条目文案：折叠=首字字形 + tooltip 全名；展开=恢复全名。
        for (id, button) in nav_for_toggle.iter() {
            let label = nav_label_for(id);
            if collapsed {
                button.set_label(&crate::pages::nav_item_glyph(label));
                button.set_tooltip_text(Some(label));
            } else {
                button.set_label(label);
                button.set_tooltip_text(None);
            }
        }
        rail_log.append(
            LogLevel::Info,
            if collapsed {
                "侧栏折叠为图标栏"
            } else {
                "侧栏展开"
            },
        );
    });
    header.pack_start(&toggle);

    let search = Entry::new();
    search.set_placeholder_text(Some("搜索图片 / 音乐 / 书籍 …"));
    search.set_width_request(220);
    search.add_css_class("hermitix-entry");
    header.set_title_widget(Some(&search));
    let search_status = shell.status_label.clone();
    let search_log = shell.log.clone();
    search.connect_changed(move |entry| {
        let term = entry.text().to_string();
        let text = if term.is_empty() {
            "就绪".to_string()
        } else {
            format!("搜索：{term}（检索接线随域批次）")
        };
        search_status.set_text(&text);
    });
    // 检索落日志走 Enter 提交（connect_activate）：逐字符 changed 太噪。
    search.connect_activate(move |entry| {
        let term = entry.text().to_string();
        if !term.is_empty() {
            search_log.append(LogLevel::Info, &format!("检索：{term}"));
        }
    });

    // 会话状态（任务 B-2）：服务端地址未配置时显式提示，禁「假连接」文案。
    let initial_session = match &server.server_url {
        Some(url) => format!("{url} · 未登录"),
        None => "未配置服务端地址".to_string(),
    };
    shell.session_label.set_text(&initial_session);
    shell.session_label.add_css_class("hermitix-status");
    header.pack_end(&shell.session_label);
    // 登录入口：按钮即当前会话状态（未登录=「登录」；已登录=「登出」）。
    // 动作挂 win.login（未登录=切登录栈页；已登录=本地登出），按钮文案随
    // 会话状态收敛刷新（apply_session），禁裸 connect_clicked 双收口。
    shell.login_button.set_action_name(Some("win.login"));
    shell.login_button.set_label("登录");
    shell.login_button.add_css_class("hermitix-btn-ghost");
    header.pack_end(&shell.login_button);
    // 2026-12-04 改版：头部「设置」按钮移除——设置入口收敛至侧栏底部系统区
    // （与登录同权不同重），头部只保留会话状态与登录/登出切换，减双入口冗余。
    // win.preferences 动作保留（快捷键与壳层 API 仍可用唯一收口）。

    build_session_actions(shell);
    header
}

pub(super) fn build_server_wrappers(
    server: &ServerSettingsContext,
    shell: &UiShell,
) -> ServerSettingsContext {
    let server_save: SaveServerFn = {
        let inner_save = server.on_save.clone();
        let save_status = shell.status_label.clone();
        let save_log = shell.log.clone();
        Rc::new(move |server_url: Option<String>| {
            let target = server_url.clone().unwrap_or_else(|| "（清除）".to_string());
            match inner_save(server_url) {
                Ok(()) => {
                    save_status.set_text(&format!("服务端地址已保存：{target}"));
                    save_log.append(LogLevel::Info, &format!("服务端地址已保存：{target}"));
                    Ok(())
                }
                Err(error) => {
                    save_status.set_text(&format!("服务端地址保存失败：{error}"));
                    save_log.append(LogLevel::Warn, &format!("服务端地址保存失败：{error}"));
                    Err(error)
                }
            }
        })
    };
    let server_probe: ProbeServerFn = {
        let inner_probe = server.on_probe.clone();
        let probe_status = shell.status_label.clone();
        let probe_log = shell.log.clone();
        Rc::new(move |base_url: &str| match inner_probe(base_url) {
            Ok(detail) => {
                probe_status.set_text(&format!("服务端测试：{detail}"));
                probe_log.append(LogLevel::Info, &format!("服务端测试：{detail}"));
                Ok(detail)
            }
            Err(error) => {
                probe_status.set_text(&format!("服务端测试失败：{error}"));
                probe_log.append(LogLevel::Warn, &format!("服务端测试失败：{error}"));
                Err(error)
            }
        })
    };
    ServerSettingsContext {
        server_url: server.server_url.clone(),
        candidates: server.candidates.clone(),
        on_save: server_save,
        on_probe: server_probe,
    }
}

pub(super) fn build_session_actions(shell: &UiShell) {
    // 登录 action（任务 B-2 + B-2b）：按钮与快捷键共用唯一入口——未登录切
    // 登录栈页（win.navigate，非模态），已登录点击=登出（本地会话清除；
    // 禁调不存在的服务端 logout 端点）。
    let login_action = SimpleAction::new("login", None);
    let login_for_action = shell.login.clone().expect("login 页恒构建");
    let window_for_login = shell.window.clone();
    let log_for_login = shell.log.clone();
    login_action.connect_activate(move |_, _| {
        if login_for_action.logout_enabled() {
            login_for_action.activate_logout();
            return;
        }
        gtk4::gio::prelude::ActionGroupExt::activate_action(
            &window_for_login,
            "navigate",
            Some(&LOGIN_ID.to_variant()),
        );
        log_for_login.append(LogLevel::Info, "打开登录页");
    });
    shell.window.add_action(&login_action);

    // 外观设置与导航同属窗口动作：按钮、快捷键、冒烟测试共用唯一入口
    // （B-2b：切设置栈页；设置页由壳层即时构建，动作只负责导航收口）。
    let preferences_action = SimpleAction::new("preferences", None);
    let window_for_preferences = shell.window.clone();
    let log_for_preferences = shell.log.clone();
    preferences_action.connect_activate(move |_, _| {
        log_for_preferences.append(LogLevel::Info, "打开设置页");
        gtk4::gio::prelude::ActionGroupExt::activate_action(
            &window_for_preferences,
            "navigate",
            Some(&SETTINGS_ID.to_variant()),
        );
    });
    shell.window.add_action(&preferences_action);

    // 批次 RT-3：阅读器 action（win.reader）——书籍页「打开阅读器」与
    // 程序化入口（RT-5 冒烟）共用；None=未接线，不注册（activate 空动作=no-op）。
    if let Some(reader_window) = shell.reader_window.clone() {
        let reader_action = SimpleAction::new("reader", None);
        reader_action.connect_activate(move |_, _| {
            reader_window.present();
        });
        shell.window.add_action(&reader_action);
    }
}

pub(super) fn build_log_action(shell: &UiShell) -> SimpleAction {
    // —— 日志面板折叠/展开 action：状态栏按钮与 F12 共用唯一收口 ——
    let log_for_action = shell.log.clone();
    let log_action = SimpleAction::new("toggle-log", None);
    log_action.connect_activate(move |_, _| {
        let next = !log_for_action.is_expanded();
        log_for_action.set_expanded(next);
    });
    shell.window.add_action(&log_action);
    log_action
}

pub(super) fn build_tail_panels(
    shell: &UiShell,
    body: gtk4::Paned,
    music_page: Option<MusicPage>,
) -> gtk4::Box {
    // —— 日志面板（任务 A）：Paned 承载 body + Revealer(log)，分隔条即拖拽调高手柄 ——
    let log_paned = Paned::new(Orientation::Vertical);
    log_paned.add_css_class("hermitix-log-paned");
    log_paned.set_start_child(Some(body.upcast_ref::<gtk4::Widget>()));
    // 2026-07-11（Q-P53）：外层竖直 Paned 默认 shrink=true -> **侧栏被二次压缩**
    // （body 已禁 shrink 仍被外层压到 ~125px）-> 同禁。
    log_paned.set_shrink_start_child(false);
    log_paned.set_end_child(Some(shell.log.widget()));
    log_paned.set_vexpand(true);
    log_paned.set_hexpand(true);
    // resize-start-child 默认 TRUE：窗口缩放由 body 吸收，日志面板保持拖拽高度。
    shell.log.attach_paned(&log_paned);

    // —— 根纵向容器：Paned(body+log) / statusbar（标题栏在窗口层，不占内容行）——
    let root = gtk4::Box::new(Orientation::Vertical, 0);
    root.add_css_class("hermitix-root");
    root.append(&log_paned);

    // —— 音乐迷你条（壳层常驻；无播放隐藏，占位不挤内容）——
    // 控制经音乐页代发（同一 request 回路，事件仍回音乐页 apply——壳层不做域二夺）；
    // 条体点击=win.navigate 音乐页；显隐/文案由 500ms 轮询桥镜像 now-playing 三件套。
    let mini = music_page.as_ref().map(|music_page| {
        let page_for_control = music_page.clone();
        let on_request = Rc::new(move |request: crate::music::MusicRequest| {
            page_for_control.request_via_mini(request);
        }) as Rc<dyn Fn(crate::music::MusicRequest)>;
        let window_for_open = shell.window.clone();
        let on_open = Rc::new(move || {
            gtk4::gio::prelude::ActionGroupExt::activate_action(
                &window_for_open,
                "navigate",
                Some(&crate::pages::MUSIC_ID.to_variant()),
            );
        }) as Rc<dyn Fn()>;
        MiniBar::build(on_request, on_open)
    });
    if let Some(mini) = mini.as_ref() {
        root.append(mini.root());
    }
    // 轮询桥（500ms，与歌词 tick 同节律；稳态空转=隐藏条不重渲）。
    if let (Some(mini), Some(music_page)) = (mini, music_page.as_ref()) {
        let mini_tick = mini.clone();
        let page_tick = music_page.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            let state = MiniBarState {
                title: page_tick.now_playing_title(),
                playing: page_tick.is_playing(),
                position_ms: page_tick.last_position_ms(),
            };
            mini_tick.apply(&state);
            gtk4::glib::ControlFlow::Continue
        });
    }

    // —— StatusBar（footer32）：左=状态文案，右=日志折叠按钮 + 域计数 ——
    let statusbar = gtk4::Box::new(Orientation::Horizontal, 0);
    statusbar.add_css_class("hermitix-statusbar");
    statusbar.set_height_request(crate::theme::STATUSBAR_HEIGHT);
    shell.status_label.set_halign(Align::Start);
    shell.status_label.set_margin_start(16);
    shell.status_label.add_css_class("hermitix-status");
    statusbar.append(&shell.status_label);
    let log_toggle = shell.log.toggle_button();
    log_toggle.set_hexpand(true);
    log_toggle.set_halign(Align::End);
    statusbar.append(&log_toggle);
    let domain_count = Label::new(Some("5 域 · 本地缓存就绪"));
    domain_count.set_halign(Align::End);
    domain_count.set_margin_end(16);
    domain_count.add_css_class("hermitix-status");
    statusbar.append(&domain_count);
    root.append(&statusbar);
    root
}
