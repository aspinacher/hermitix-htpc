//! hermitix 应用外壳。
//!
//! 纪律（02 §5 / R5）：app 不写业务逻辑——main.rs >300 行即重构信号，CI 行数门禁值守；
//! app 是唯一 feature hub（渠道特性 minimal/standard/full/headless 在本包汇总触发）。
//! GTK 全部收敛于 hermitix-ui（主文档裁决：core 不得出现 use gtk；app 不直接依赖 gtk 族）。

// 阅读/语音批 RT-2：朗读后端（BOO-14 app 层 SAPI 实现；端口与跟读态归
// hermitix-book tts.rs，本模块仅 Win32 出声三动作）。
// cfg 收敛到 feature="book"（不再要求 not(lobby)）：book+lobby 渠道由 RT-4
// reader 桥消费 default_speech_output()；book 无 lobby 渠道由 main 末尾
// _speech_backend 保活（防 dead_code，零调用）。无 book 渠道整模块不进依赖图。
#[cfg(feature = "book")]
mod speech;
// 批次 C-1：媒体桥（视频域分类管理/检索/批量的组装层；双渠道门：media 域
// 客户端 + lobby 登录会话缺一即回落占位页，禁渠道外假功能）。
#[cfg(all(feature = "media", feature = "lobby"))]
mod media;
// 阅读/语音批 RT-4：阅读桥（app 侧阅读宿主组装——presign → net::download →
// BookLocalStore → FollowAlong/SpeechOutput + ConfigStore [book]/[tts] 段 +
// font_scale/user_id 注入；双渠道门：book 域客户端 + lobby 登录会话缺一即
// 回落 None，standard 渠道无 book 特性→reader_context 恒 None）。
#[cfg(all(feature = "book", feature = "lobby"))]
mod reader;
// 批次 RT-11：学习桥（learn 域 app 组装层——decks::list/cards::list 缓存优先
// 读 + 会话令牌库共享 D-C-01；双渠道门：learn 域客户端 + lobby 登录会话缺一
// 即回落 None，无 learn 渠道→learn_context 恒 None，页内显式未启用反馈）。
#[cfg(all(feature = "learn", feature = "lobby"))]
mod learn;
// 任务 B-2：登录会话桥（tokio runtime + AuthAdapter；渠道回落内建 cfg）。
mod session;
// 批次 Q1：Profile 成员切换 relaunch（登录页成员列表点击非当前成员 → 先退后起，
// --profile=<name> 重算启动参数；与 P1-6 泄漏重启同范式，见 switch 模块 doc）。
// 不加 headless cfg：session::login_context（全渠道编译）引用本模块，头less 渠道
// 无登录页调用点，模块零成本静默。
mod switch;
// 批次 P1-6：泄漏哨兵桥（07 §7.3：RSS 斜率检出 → 优雅重启；GUI 渠道才接线，
// headless 无 GTK 生命周期概念）。
#[cfg(not(feature = "headless"))]
mod leak;

fn main() -> hermitix_ui::glib::ExitCode {
    // 共享层常驻（非可选依赖）——渠道自证输出
    println!(
        "shared: {} {} {} {} {}",
        hermitix_core::CRATE_NAME,
        hermitix_net::CRATE_NAME,
        hermitix_cache::CRATE_NAME,
        hermitix_ui::CRATE_NAME,
        hermitix_settings::CRATE_NAME,
    );
    // 域层按渠道特性编译进（feature hub 唯一接线端）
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

    use hermitix_core::config::{ConfigStore, ParentalPrefs};
    use hermitix_core::profile::Profile;
    use hermitix_ui::parental::ParentalSettingsContext;
    use hermitix_ui::server_settings::ServerSettingsContext;

    let profile = match Profile::resolve() {
        Ok(profile) => profile,
        Err(error) => {
            eprintln!("hermitix-ui Profile 解析失败：{error}");
            return hermitix_ui::glib::ExitCode::FAILURE;
        }
    };
    let store = match ConfigStore::load(&profile) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("hermitix-ui 配置加载失败：{error}");
            return hermitix_ui::glib::ExitCode::FAILURE;
        }
    };
    let appearance = store.config().appearance;
    // 服务端地址随 Profile 配置；未配置时启动状态显式提示（禁默认地址兜底）。
    let server_url = store.config().server_url;
    let startup_status = if store.warnings().is_empty() {
        match &server_url {
            Some(url) => format!("Profile {} · 服务端 {url}", profile.name()),
            None => format!("Profile {} · 未配置服务端地址", profile.name()),
        }
    } else {
        format!("配置警告：{}", store.warnings().join("；"))
    };
    let store = Rc::new(RefCell::new(store));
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
    let inject_save_failure = std::env::var_os("HERMITIX_UI_SMOKE_FAIL_SAVE").is_some();
    // Q9-b PIN 冒烟 seam（仅冒烟注入令校验恒过；生产恒显式失败——同
    // HERMITIX_UI_SMOKE_FAIL_SAVE 范式，不是用户可见的绕过通道）。
    let smoke_pin_unlock = std::env::var_os("HERMITIX_UI_SMOKE_PIN").is_some();
    // 批次 Q9-b：家长控制区块上下文（读 parental_policy 生效口 / 写
    // save_parental_prefs；explicit=段是否显式配置——首进引导态依据）。
    let parental_context = ParentalSettingsContext {
        policy: store.borrow().config().parental_policy(),
        explicit: store.borrow().config().parental.is_some(),
        on_save: {
            let store = store.clone();
            Rc::new(move |prefs: ParentalPrefs| {
                store
                    .borrow_mut()
                    .save_parental_prefs(prefs)
                    .map_err(|error| error.to_string())
            })
        },
        on_verify_pin: Rc::new(move |_pin: &str| {
            if smoke_pin_unlock {
                return Ok(());
            }
            Err(
                "PIN 校验通道未接线：家长控制 PIN 随账号管理批次接入（B-17 服务端 argon2id）"
                    .to_string(),
            )
        }),
    };
    let server_context = ServerSettingsContext {
        server_url,
        // 局域网候选（任务 B-1：环境变量兜底；mDNS/子网扫描随 B-3 汇入同一列表）。
        candidates: hermitix_net::discovery::server_from_env()
            .into_iter()
            .collect(),
        on_save: {
            let store = store.clone();
            Rc::new(move |server_url: Option<String>| {
                store
                    .borrow_mut()
                    .save_server_url(server_url)
                    .map_err(|error| error.to_string())
            })
        },
        on_probe: Rc::new(|base_url: &str| {
            hermitix_net::discovery::probe_base_url(
                base_url,
                hermitix_net::discovery::PROBE_TIMEOUT,
            )
        }),
    };
    hermitix_ui::run(
        appearance,
        Some(startup_status),
        move |appearance| {
            if inject_save_failure {
                return Err("冒烟注入：配置不可写".to_string());
            }
            store
                .borrow_mut()
                .save_appearance(appearance)
                .map_err(|error| error.to_string())
        },
        server_context,
        parental_context,
        login_bridge.login_context(),
        media_context,
        reader_context,
        learn_context,
    )
}

/// 媒体页上下文（批次 C-1）：media+lobby 双渠道才具备域客户端与登录会话；
/// minimal 等单渠道显式回落 None（视频页占位骨架，禁渠道外假功能）。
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

/// 学习页上下文（批次 RT-11）：learn+lobby 双渠道才具备域客户端与登录会话；
/// minimal 等单渠道显式回落 None（学习页占位骨架，禁渠道外假功能）。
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
