//! hermitix 应用外壳。
//!
//! 纪律（02 §5 / R5）：app 不写业务逻辑——main.rs >300 行即重构信号，CI 行数门禁值守；
//! app 是唯一 feature hub（渠道特性 minimal/standard/full/headless 在本包汇总触发）；
//! GTK 全部收敛于 hermitix-ui（主文档裁决：core 不得出现 use gtk；app 不直接依赖 gtk 族）。

// 阅读/语音批 RT-2：朗读后端（BOO-14 SAPI）；cfg=feature"book"（book+lobby 由 RT-4 reader 桥消费）。
#[cfg(feature = "book")]
mod speech;
// 批次 C-1：媒体桥（分类管理/检索/批量组装；双渠道门缺一回落占位页）。
#[cfg(all(feature = "media", feature = "lobby"))]
mod media;
// 阅读/语音批 RT-4：阅读桥（presign→download→BookLocalStore→跟读/朗读 + [book]/[tts] 段）。
#[cfg(all(feature = "book", feature = "lobby"))]
mod reader;
// 批次 RT-11：学习桥（缓存优先读 + 令牌库共享 D-C-01；双渠道门缺一回落 None）。
#[cfg(all(feature = "learn", feature = "lobby"))]
mod learn;
// 图片域首批（2026-12-05）：时间线只读桥（缓存优先读 + 缩略图/原图走 B1
// 下载引擎 + 令牌库共享 D-C-01；双渠道门缺一回落 None，图片位落占位骨架）。
#[cfg(all(feature = "vision", feature = "lobby"))]
mod vision;
// 音乐域首批（2026-12-05）：曲库桥（检索镜像优先 + 收藏本地累积先行；
// 双渠道门缺一回落 None，音乐位落占位骨架；播放后端未接线=无播放请求）。
#[cfg(feature = "music")]
mod music;
#[cfg(all(feature = "music", feature = "lobby"))]
#[cfg(all(feature = "music", feature = "media"))]
mod music_backend;
// 任务 B-2：登录会话桥（tokio runtime + AuthAdapter；渠道回落内建 cfg）。
mod session;
// 设置页三区上下文构造（B-1/B-2 服务端区 / Q9-b 家长控制 / 2026-12-04 存储
// 探测区；R5 main.rs 行数门禁下沉，组装接线归 settings 模块）。
mod settings;
// 批次 Q1：成员切换 relaunch（先退后起 + --profile= 重算参数；P1-6 同范式）。
// 无 headless cfg：login_context 引用本模块，headless 零调用点零成本静默。
mod switch;
// 批次 P1-6：泄漏哨兵桥（07 §7.3 RSS 斜率→优雅重启；GUI 渠道接线）。
#[cfg(not(feature = "headless"))]
mod download;
mod leak;
mod log_export;
mod routes;
#[cfg(not(feature = "headless"))]
mod single_instance; // ㊿+13轮：单实例保护（headless 不启用，CI 并发 smoke 互不阻塞）

fn main() -> hermitix_ui::glib::ExitCode {
    // 共享层常驻 + 域层按渠道编译（feature hub 唯一接线端）；渠道自证输出（M0 契约）。
    println!(
        "shared: {} {} {} {} {}",
        hermitix_core::CRATE_NAME,
        hermitix_net::CRATE_NAME,
        hermitix_cache::CRATE_NAME,
        hermitix_ui::CRATE_NAME,
        hermitix_settings::CRATE_NAME,
    );
    #[cfg(feature = "media")]
    println!("domain: {}", hermitix_media::CRATE_NAME);
    #[cfg(feature = "vision")]
    println!("domain: {}", hermitix_vision::CRATE_NAME);
    #[cfg(feature = "music")]
    println!("domain: {}", hermitix_music::CRATE_NAME);
    #[cfg(feature = "book")]
    println!("domain: {}", hermitix_book::CRATE_NAME);
    #[cfg(feature = "lobby")]
    println!("domain: {}", hermitix_lobby::CRATE_NAME);
    #[cfg(feature = "office")]
    println!("domain: {}", hermitix_office::CRATE_NAME);
    #[cfg(feature = "learn")]
    println!("domain: {}", hermitix_learn::CRATE_NAME);
    #[cfg(not(any(
        feature = "media",
        feature = "vision",
        feature = "music",
        feature = "book",
        feature = "lobby",
        feature = "office",
        feature = "learn"
    )))]
    println!("domain: (none enabled)");
    // 阅读/语音批 RT-2：朗读后端编译期接线（Win32 SAPI / 非 Windows 静音回落）。
    // book+lobby 渠道由 RT-4 阅读桥惰性持有实例（首播才在 tokio 线程构造，
    // 规避 GDK 主线程 STA 与 SAPI MTA 初始化冲突）；仅 book 无 lobby 渠道
    // 在此保活（取函数引用防 dead_code——不在主线程真构造，同规避）。
    #[cfg(all(feature = "book", not(feature = "lobby")))]
    let _speech_backend = speech::default_speech_output;
    // GTK4 壳层入口（05-前端实现详设 §9）；headless 渠道不解析 GUI 配置。
    #[cfg(not(feature = "headless"))]
    return run_gui();
    #[cfg(feature = "headless")]
    hermitix_ui::glib::ExitCode::SUCCESS
}

#[cfg(not(feature = "headless"))]
fn run_gui() -> hermitix_ui::glib::ExitCode {
    use std::cell::RefCell;
    use std::rc::Rc;

    use hermitix_core::config::ConfigStore;
    use hermitix_core::profile::Profile;
    use settings::{
        about_context, feedback_context, parental_context, server_context, storage_context,
    };

    let profile = match Profile::resolve() {
        Ok(profile) => profile,
        Err(error) => {
            eprintln!("hermitix-ui Profile 解析失败：{error}");
            return hermitix_ui::glib::ExitCode::FAILURE;
        }
    };
    // ㊿+13轮：单实例保护（用户实测「双窗口」根因）——已有实例不新开窗口（headless 不启用）。
    #[cfg(not(feature = "headless"))]
    let _instance_lock = single_instance::guard(&profile);
    let store = match ConfigStore::load(&profile) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("hermitix-ui 配置加载失败：{error}");
            return hermitix_ui::glib::ExitCode::FAILURE;
        }
    };
    let appearance = store.config().appearance;
    // ⑳轮（Q-P27）：下载限速初值（`[network] bandwidth_limit_kbps`；未配置 → 0 = 不限速）
    // → **先于** engine 首次构造记入（engine 惰性构造；否则首启动不限速 = 口径分裂）。
    download::set_initial_limit_kbps(store.config().download_bandwidth_limit_kbps.unwrap_or(0));
    // Q1 余项：壳层启动落位（上次记录的域页；None=总览）。
    let initial_domain = store.config().last_active_domain;
    // ⑪轮：域内路由恢复记录（[shell] last_route；与域记录**两个事实**：域记录决定「进哪个域」，路由记录决定「在该域哪页」）。
    let initial_route = store.config().last_route;
    // 服务端地址随 Profile 配置；未配置时启动状态显式提示（禁默认地址兜底）。
    let server_url = store.config().server_url;
    let startup_status = if store.warnings().is_empty() {
        // ㊿+17轮（去重）：服务端地址只留 header 一处（会话标签）；状态栏只报 Profile 名。
        format!("Profile {}", profile.name())
    } else {
        format!("配置警告：{}", store.warnings().join("；"))
    };
    let store = Rc::new(RefCell::new(store));
    // Q1 余项：域切换落盘（壳层导航收口 → ConfigStore [shell] 段；冒烟注入失败
    // 路径同外观保存口径 HERMITIX_UI_SMOKE_FAIL_SAVE）。
    // ⑩轮：落盘回调已下沉到 routes 模块（该模块内读同一冒烟开关；域/路由共用一条故障注入通道）。
    let store_for_domain = store.clone();
    // 批次 P1-6：泄漏哨兵启动期接线（07 §7.3；段缺席=不启动、非法=显式失败，
    // 口径与返回值零义务——详见 leak 模块 doc）。
    #[cfg(not(feature = "headless"))]
    leak::spawn_sentinel(&store);
    // 任务 B-2：登录会话桥与配置存储共享同一句柄（提交时读当前服务端地址，
    // 设置页改址即时生效；桥持有 runtime 贯穿 GTK 生命周期）。批次 Q1：持
    // 启动期 Profile 实例（家庭成员列表/切换的数据源——切换后由 relaunch 的
    // 新实例刷新，本进程内快照不热刷新）。
    let login_bridge = session::LoginBridge::new(store.clone(), profile.clone());
    // 批次 C-1：媒体页上下文（双渠道才构造；否则 None=视频页回落占位骨架）。
    let media_context = media_context(&login_bridge, &profile, store.clone());
    // 阅读/语音批 RT-4：阅读器上下文（双渠道才构造：book 域客户端 + lobby
    // 登录会话；桥内持朗读后端与 user_id 实时单元，配置权威源=ConfigStore）。
    let reader_context = reader_context(&login_bridge, &profile, store.clone());
    // 批次 RT-11：学习页上下文（双渠道才构造：learn 域客户端 + lobby 登录
    // 会话；Refresh/SelectDeck 请求经 LearnBridge 执行器走域层缓存优先读）。
    let learn_context = learn_context(&login_bridge, &profile, store.clone());
    // 2026-12-05 图片域首批：时间线上下文（双渠道才构造；缺一回落 None）。
    let vision_context = vision_context(&login_bridge, &profile, store.clone());
    // 2026-12-05 音乐域首批：曲库上下文（双渠道才构造；缺一回落 None）。
    let music_context = music_context(&login_bridge, &profile, store.clone());
    let inject_save_failure = std::env::var_os("HERMITIX_UI_SMOKE_FAIL_SAVE").is_some();
    // 外观保存闭包独占一份 store 克隆（Rc 零成本）→ 参数位后续仍可用原 store。
    let store_for_appearance = store.clone();
    // 设置类上下文构造**下沉 settings fn**（R5 薄入口：参数位直接构造，不留 let 绑定）。
    hermitix_ui::run(
        appearance,
        Some(startup_status),
        move |appearance| {
            if inject_save_failure {
                return Err("冒烟注入：配置不可写".to_string());
            }
            store_for_appearance
                .borrow_mut()
                .save_appearance(appearance)
                .map_err(|error| error.to_string())
        },
        server_context(server_url.clone(), &store),
        parental_context(&store),
        about_context(),
        feedback_context(&store, &login_bridge),
        login_bridge.login_context(),
        media_context,
        reader_context,
        learn_context,
        vision_context,
        music_context,
        storage_context(&store, &login_bridge),
        initial_domain,
        initial_route,
        // ⑩轮：域/路由落盘回调下沉到 app/src/routes.rs（main.rs 只调用——R5 门禁「app 入口 ≤300 行」）。
        routes::save_domain_callback(store_for_domain.clone()),
        routes::save_route_callback(store_for_domain.clone()),
        // ㊿+18轮：窗口初始尺寸（[shell] width/height；取值下沉 settings，main 只调）。
        settings::window_size(&store),
        log_export::log_export_callback(&profile.dir()),
        settings::diagnostic_context(&profile, server_url),
    )
}

/// 媒体页上下文（批次 C-1）：media+lobby 双渠道门，缺一回落 None（禁假功能）。
#[cfg(all(feature = "media", feature = "lobby"))]
fn media_context(
    login_bridge: &session::LoginBridge,
    profile: &hermitix_core::profile::Profile,
    store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::media::MediaPageContext> {
    Some(media::context(login_bridge, profile, store))
}

#[cfg(not(all(feature = "media", feature = "lobby")))]
fn media_context(
    _login_bridge: &session::LoginBridge,
    _profile: &hermitix_core::profile::Profile,
    _store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::media::MediaPageContext> {
    None
}

/// 阅读器上下文（阅读/语音批 RT-4）：双渠道门（book + lobby）才具备阅读域
/// 客户端与登录会话——presign → net::download → BookLocalStore →
/// FollowAlong/SpeechOutput + ConfigStore [book]/[tts] 段 + font_scale/user_id
/// 注入均由 reader 桥承载。缺任一渠道（standard=media+vision+lobby 无 book）
/// 显式回落 None：书籍页「打开阅读器」给未启用反馈（诚实回落，禁渠道外假功能）。
#[cfg(all(feature = "book", feature = "lobby"))]
fn reader_context(
    login_bridge: &session::LoginBridge,
    profile: &hermitix_core::profile::Profile,
    store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::reader::ReaderPageContext> {
    Some(reader::context(login_bridge, profile, store))
}

#[cfg(not(all(feature = "book", feature = "lobby")))]
fn reader_context(
    _login_bridge: &session::LoginBridge,
    _profile: &hermitix_core::profile::Profile,
    _store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::reader::ReaderPageContext> {
    None
}

/// 学习页上下文（批次 RT-11）：learn+lobby 双渠道门，缺一回落 None（禁假功能）。
#[cfg(all(feature = "learn", feature = "lobby"))]
fn learn_context(
    login_bridge: &session::LoginBridge,
    profile: &hermitix_core::profile::Profile,
    store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::learn::LearnPageContext> {
    Some(learn::context(login_bridge, profile, store))
}

#[cfg(not(all(feature = "learn", feature = "lobby")))]
fn learn_context(
    _login_bridge: &session::LoginBridge,
    _profile: &hermitix_core::profile::Profile,
    _store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::learn::LearnPageContext> {
    None
}

/// 图片域时间线上下文（2026-12-05 首批；双渠道门 vision+lobby）。
#[cfg(all(feature = "vision", feature = "lobby"))]
fn vision_context(
    login_bridge: &session::LoginBridge,
    profile: &hermitix_core::profile::Profile,
    store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::vision::VisionPageContext> {
    Some(vision::context(login_bridge, profile, store))
}

#[cfg(not(all(feature = "vision", feature = "lobby")))]
fn vision_context(
    _login_bridge: &session::LoginBridge,
    _profile: &hermitix_core::profile::Profile,
    _store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::vision::VisionPageContext> {
    None
}

/// 音乐域曲库上下文（2026-12-05 首批；双渠道门 music+lobby）。
#[cfg(all(feature = "music", feature = "lobby"))]
fn music_context(
    login_bridge: &session::LoginBridge,
    profile: &hermitix_core::profile::Profile,
    store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::music::MusicPageContext> {
    Some(music::context(login_bridge, profile, store))
}

#[cfg(not(all(feature = "music", feature = "lobby")))]
fn music_context(
    _login_bridge: &session::LoginBridge,
    _profile: &hermitix_core::profile::Profile,
    _store: std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>,
) -> Option<hermitix_ui::music::MusicPageContext> {
    None
}
