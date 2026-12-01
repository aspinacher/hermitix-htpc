//! hermitix 应用外壳。
//!
//! 纪律（02 §5 / R5）：app 不写业务逻辑——main.rs >300 行即重构信号，CI 行数门禁值守；
//! app 是唯一 feature hub（渠道特性 minimal/standard/full/headless 在本包汇总触发）。
//! GTK 全部收敛于 hermitix-ui（主文档裁决：core 不得出现 use gtk；app 不直接依赖 gtk 族）。

// 阅读/语音批 RT-2：朗读后端（BOO-14 app 层 SAPI 实现；端口与跟读态归
// hermitix-book tts.rs，本模块仅 Win32 出声三动作；真组装在 RT-4）。
#[cfg(feature = "book")]
mod speech;
// 批次 C-1：媒体桥（视频域分类管理/检索/批量的组装层；双渠道门：media 域
// 客户端 + lobby 登录会话缺一即回落占位页，禁渠道外假功能）。
#[cfg(all(feature = "media", feature = "lobby"))]
mod media;
// 任务 B-2：登录会话桥（tokio runtime + AuthAdapter；渠道回落内建 cfg）。
mod session;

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
    // 阅读/语音批 RT-2：朗读后端编译期接线（Win32 SAPI / 非 Windows 静音回落；
    // 贯穿 GTK 生命周期持有——出声动作零调用，真跟读组装在 RT-4 消费）。
    #[cfg(feature = "book")]
    let _speech_backend = speech::default_speech_output();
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
    // 任务 B-2：登录会话桥与配置存储共享同一句柄（提交时读当前服务端地址，
    // 设置页改址即时生效；桥持有 runtime 贯穿 GTK 生命周期）。
    let login_bridge = session::LoginBridge::new(store.clone());
    // 批次 C-1：媒体页上下文（双渠道才构造；否则 None=视频页回落占位骨架）。
    let media_context = media_context(&login_bridge, &profile, store.clone());
    // 阅读/语音批 RT-3：阅读器上下文（恒 None——app 桥组装归 RT-4：presign
    // → net::download → BookLocalStore → FollowAlong/SpeechOutput + ConfigStore
    // [reader]/[tts] 段；翻转前书籍页「打开阅读器」给显式未启用反馈）。
    let reader_context = reader_context();
    let inject_save_failure = std::env::var_os("HERMITIX_UI_SMOKE_FAIL_SAVE").is_some();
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
        login_bridge.login_context(),
        media_context,
        reader_context,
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

/// 阅读器上下文（阅读/语音批 RT-3）：RT-3 只交付 UI 模块与壳层铺设，app 桥
/// （read presign → `net::download` 落盘 → `BookLocalStore::open_epub` → 分页/
/// 进度/书签本地投影 + `FollowAlong`/SpeechOutput 跟读 + ConfigStore
/// `[reader]`/`[tts]` 段持久化 + `font_scale`/`user_id` 注入）归 RT-4 组装后
/// 在此翻 Some。恒 None 期间书籍页「打开阅读器」给显式未启用反馈（诚实回落，
/// 禁渠道外假功能）；此处不预造桥结构，防双倍体量。
fn reader_context() -> Option<hermitix_ui::reader::ReaderPageContext> {
    None
}
