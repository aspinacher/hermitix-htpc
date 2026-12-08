#![cfg(test)]
use super::parser::*;
use super::prefs::*;
use super::store::*;
use crate::profile::Profile;
use std::fs;
use std::path::Path;

fn profile(root: &Path, name: &str) -> Profile {
    Profile::with_root(root, name).unwrap()
}

#[test]
fn appearance_ids_and_indices_are_closed() {
    for (index, theme) in Theme::ALL.into_iter().enumerate() {
        assert_eq!(Theme::from_index(index as u32), theme);
        assert_eq!(Theme::parse(theme.as_str()), Some(theme));
    }
    for (index, scale) in FontScale::ALL.into_iter().enumerate() {
        assert_eq!(FontScale::from_index(index as u32), scale);
        assert_eq!(FontScale::parse(scale.as_str()), Some(scale));
    }
    assert_eq!(
        Appearance::from_selection(u32::MAX, u32::MAX),
        Appearance::default()
    );
}

#[test]
fn save_reload_round_trip_preserves_unrelated_config() {
    let root = crate::tmp::unique("config-roundtrip");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n# 保留注释\n[network]\nserver_url = \"http://server:47850\"\n\n[theme]\nmode = \"Dark\" # old\nfont_scale = 1.0\naccent_color = \"#0ea5e9\"\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    let expected = Appearance {
        theme: Theme::Ocean,
        font_scale: FontScale::ExtraLarge,
    };
    store.save_appearance(expected).unwrap();
    let reloaded = ConfigStore::load(&profile).unwrap();
    assert_eq!(reloaded.config().appearance, expected);
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert!(source.contains("# 保留注释"));
    assert!(source.contains("server_url = \"http://server:47850\""));
    assert!(source.contains("accent_color = \"#0ea5e9\""));
    assert_eq!(source.matches("mode =").count(), 1);
    assert_eq!(source.matches("font_scale =").count(), 1);
}

#[test]
fn profiles_have_independent_files_and_values() {
    let root = crate::tmp::unique("config-profile-isolation");
    let dad = profile(&root, "dad");
    let kid = profile(&root, "kid");
    let mut dad_store = ConfigStore::load(&dad).unwrap();
    let mut kid_store = ConfigStore::load(&kid).unwrap();
    dad_store
        .save_appearance(Appearance {
            theme: Theme::Ocean,
            font_scale: FontScale::ExtraLarge,
        })
        .unwrap();
    kid_store
        .save_appearance(Appearance {
            theme: Theme::Light,
            font_scale: FontScale::Small,
        })
        .unwrap();
    assert_ne!(dad.config_path(), kid.config_path());
    assert_eq!(
        ConfigStore::load(&dad).unwrap().config().appearance,
        Appearance {
            theme: Theme::Ocean,
            font_scale: FontScale::ExtraLarge,
        }
    );
    assert_eq!(
        ConfigStore::load(&kid).unwrap().config().appearance,
        Appearance {
            theme: Theme::Light,
            font_scale: FontScale::Small,
        }
    );
}

#[test]
fn grandpa_defaults_large_without_creating_a_file() {
    let root = crate::tmp::unique("config-grandpa-default");
    let profile = profile(&root, "grandpa");
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(store.config().appearance.font_scale, FontScale::Large);
    assert!(!profile.config_path().exists());
}

#[test]
fn server_url_parses_from_network_section() {
    let root = crate::tmp::unique("config-server-parse");
    // 缺节同样为 None（先取独立 Profile，避免遮蔽 profile() 助手）
    assert_eq!(
        ConfigStore::load(&profile(&crate::tmp::unique("config-server-none"), "kid"))
            .unwrap()
            .config()
            .server_url,
        None
    );
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[network]\nserver_url = ' http://nas:47850 ' # trailing\n\n[theme]\nmode = \"Ocean\"\nfont_scale = 1.25\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        store.config().server_url.as_deref(),
        Some("http://nas:47850"),
        "server_url 应去引号去空白解析（注释截断）"
    );
    // 空值按未配置处理（无默认地址兜底）
    fs::write(
        profile.config_path(),
        "[network]\nserver_url = \"\"\n[theme]\nmode = \"Dark\"\nfont_scale = 1.0\n",
    )
    .unwrap();
    assert_eq!(
        ConfigStore::load(&profile).unwrap().config().server_url,
        None
    );
}

#[test]
fn save_server_url_round_trips_and_preserves_sections() {
    let root = crate::tmp::unique("config-server-roundtrip");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[network]\nserver_url = \"http://old:47850\"\n\n[theme]\nmode = \"Ocean\"\nfont_scale = 1.25\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    store
        .save_server_url(Some("http://nas:47850".to_string()))
        .unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert_eq!(source.matches("server_url =").count(), 1, "重复键应收敛");
    assert!(source.contains("server_url = \"http://nas:47850\""));
    assert!(source.contains("mode = \"Ocean\""));
    assert!(source.contains("font_scale = 1.25"));
    assert_eq!(
        ConfigStore::load(&profile)
            .unwrap()
            .config()
            .server_url
            .as_deref(),
        Some("http://nas:47850")
    );
    // 清除：键消失、其余键保留
    store.save_server_url(None).unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert!(!source.contains("server_url"));
    assert!(source.contains("mode = \"Ocean\""));
    assert_eq!(
        ConfigStore::load(&profile).unwrap().config().server_url,
        None
    );
}

#[test]
fn save_server_url_appends_missing_network_section() {
    let root = crate::tmp::unique("config-server-append");
    let profile = profile(&root, "dad");
    let mut store = ConfigStore::load(&profile).unwrap();
    store
        .save_server_url(Some("192.168.1.10".to_string()))
        .unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert!(source.contains("[network]"), "缺节时应追加 [network] 节");
    assert!(source.contains("server_url = \"192.168.1.10\""));
    // 追加不得破坏 theme 段（save 后外观仍可读回）
    assert_eq!(
        ConfigStore::load(&profile).unwrap().config().appearance,
        store.config().appearance
    );
}

#[test]
fn invalid_values_fall_back_with_visible_warnings() {
    let root = crate::tmp::unique("config-invalid-values");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "[theme]\nmode = \"System\"\nfont_scale = 3.0\ncustom = true\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(store.config().appearance, Appearance::default());
    assert_eq!(store.warnings().len(), 2);
}

#[test]
fn missing_theme_section_is_appended_without_dropping_other_sections() {
    let source = "version = 5\n[network]\nserver_url = \"http://server\"\n";
    let updated = update_appearance(
        source,
        Appearance {
            theme: Theme::Light,
            font_scale: FontScale::Large,
        },
    );
    assert!(updated.contains("[network]\nserver_url = \"http://server\""));
    assert!(updated.contains("[theme]\nmode = \"Light\"\nfont_scale = 1.25\n"));
}

#[test]
fn interrupted_swap_recovers_last_complete_config() {
    let root = crate::tmp::unique("config-backup-recovery");
    let profile = profile(&root, "dad");
    let mut store = ConfigStore::load(&profile).unwrap();
    store
        .save_appearance(Appearance {
            theme: Theme::Light,
            font_scale: FontScale::Large,
        })
        .unwrap();
    fs::rename(profile.config_path(), backup_path(&profile.config_path())).unwrap();
    assert!(!profile.config_path().exists());
    let recovered = ConfigStore::load(&profile).unwrap();
    assert_eq!(recovered.config().appearance.theme, Theme::Light);
    assert!(profile.config_path().exists());
    assert!(!backup_path(&profile.config_path()).exists());
}

#[test]
fn save_failure_is_returned_not_reported_as_success() {
    let root = crate::tmp::unique("config-save-failure");
    let blocking_file = root.join("not-a-directory");
    fs::write(&blocking_file, "file").unwrap();
    let profile = profile(&blocking_file, "dad");
    let mut store = ConfigStore::load(&profile).unwrap();
    assert!(store.save_appearance(Appearance::default()).is_err());
}

#[test]
fn reader_section_parses_and_passes_theme_through_unvalidated() {
    let root = crate::tmp::unique("config-reader-parse");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[book]\nfont_size = 18.5\nline_height = 1.4\nmargin_ratio = 0.1\ntheme = \"midnight\" # 未知主题键\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    let reader = store.config().reader.expect("四键齐应为 Some");
    assert_eq!(reader.font_size, 18.5);
    assert_eq!(reader.line_height, 1.4);
    assert_eq!(reader.margin_ratio, 0.1);
    // core 不复制域闭集：未知键原样透传（合法性归域 ReaderTheme::parse），
    // 且不产生 warning——值域裁决单一事实源在域层。
    assert_eq!(reader.theme, "midnight");
    assert!(store.warnings().is_empty(), "未知主题不应记 warning");
}

#[test]
fn reader_section_incomplete_falls_back_with_warning() {
    let root = crate::tmp::unique("config-reader-incomplete");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "[book]\nfont_size = 18\nline_height = oops\n[tts]\nrate = 1.5\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        store.config().reader,
        None,
        "缺键段应整体回退（app 侧用域缺省）"
    );
    assert_eq!(store.config().tts, None, "[tts] 缺 volume 键同理");
    let joined = store.warnings().join("\n");
    assert!(
        joined.contains("不是数字"),
        "非数字键应记 warning：{joined}"
    );
    assert!(
        joined.contains("阅读四旋钮配置不完整"),
        "段丢弃应记 warning：{joined}"
    );
    assert!(
        joined.contains("朗读两旋钮配置不完整"),
        "[tts] 缺键应记 warning：{joined}"
    );
}

/// 09 轮：`[shell] last_route`（域内路由记录）与 `last_active_domain`（域记录）**并存**——
/// 两个粒度两个事实；既有域记录语义**不变**（反例锚：不破坏既有契约）。
#[test]
fn shell_last_route_parses_and_round_trips_alongside_domain() {
    let root = crate::tmp::unique("config-shell-route");
    // 段缺席 = None（静默，与域记录同口径）。
    let none_profile = profile(&crate::tmp::unique("config-shell-route-none"), "kid");
    assert_eq!(
        ConfigStore::load(&none_profile)
            .unwrap()
            .config()
            .last_route,
        None
    );
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[shell]\nlast_active_domain = \"video\"\nlast_route = \"media.player\"\n\n[theme]\nmode = \"Ocean\"\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    // 正例①：两个键各自承接，互不覆盖。
    assert_eq!(
        store.config().last_route.as_deref(),
        Some("media.player"),
        "域内路由记录应原样承接（词汇校验归壳层）"
    );
    assert_eq!(
        store.config().last_active_domain.as_deref(),
        Some("video"),
        "既有域记录语义不变（两粒度并存）"
    );
    assert!(store.warnings().is_empty(), "合法记录不应记 warning");
    // 保存路由 → 重载 → 键收敛为一次，域记录不受影响。
    store.save_last_route("media.library").unwrap();
    let reloaded = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        reloaded.config().last_route.as_deref(),
        Some("media.library"),
        "保存后重载应读到新路由"
    );
    assert_eq!(
        reloaded.config().last_active_domain.as_deref(),
        Some("video"),
        "保存路由不得改动域记录"
    );
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert_eq!(
        source.matches("last_route =").count(),
        1,
        "路由键应收敛为一次"
    );
    assert_eq!(
        source.matches("last_active_domain =").count(),
        1,
        "域键应收敛为一次"
    );
    // 空串 = 清除路由记录（回域时落该域默认页），域记录仍在。
    store.save_last_route("  ").unwrap();
    let cleared = ConfigStore::load(&profile).unwrap();
    assert_eq!(cleared.config().last_route, None, "空串按未记录");
    assert_eq!(
        cleared.config().last_active_domain.as_deref(),
        Some("video"),
        "清路由不得清域记录"
    );
}

#[test]
fn shell_last_active_domain_parses_and_round_trips() {
    let root = crate::tmp::unique("config-shell-domain");
    // 段缺席 = None（静默，不产 warning——与 [leak_sentinel] 缺席同口径）。
    let none_profile = profile(&crate::tmp::unique("config-shell-none"), "kid");
    assert_eq!(
        ConfigStore::load(&none_profile)
            .unwrap()
            .config()
            .last_active_domain,
        None
    );
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[shell]\nlast_active_domain = \"video\" # 壳层恢复\n\n[theme]\nmode = \"Ocean\"\nfont_scale = 1.0\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        store.config().last_active_domain.as_deref(),
        Some("video"),
        "[shell] 段应原样承接页面 id（词汇校验归壳层）"
    );
    assert!(store.warnings().is_empty(), "合法记录不应记 warning");
    // 保存（切域落盘）→ 重载 → 段内单键收敛、其余节保留。
    store.save_last_active_domain("books").unwrap();
    let reloaded = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        reloaded.config().last_active_domain.as_deref(),
        Some("books"),
        "切域落盘后重载应读到新域"
    );
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert_eq!(
        source.matches("last_active_domain =").count(),
        1,
        "键应收敛为一次"
    );
    assert!(source.contains("mode = \"Ocean\""), "[theme] 节应原文保留");
    // 空串 = 清除记录（回落总览）。
    store.save_last_active_domain("  ").unwrap();
    assert_eq!(
        ConfigStore::load(&profile)
            .unwrap()
            .config()
            .last_active_domain,
        None,
        "空记录应按未记录处理"
    );
}

#[test]
fn shell_empty_domain_value_warns_and_ignores() {
    let root = crate::tmp::unique("config-shell-empty");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[shell]\nlast_active_domain = \"\"\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(store.config().last_active_domain, None, "空值按未记录");
    let joined = store.warnings().join("\n");
    assert!(
        joined.contains("壳层域记录"),
        "空值应记 warning（透明披露）：{joined}"
    );
}

#[test]
fn leak_sentinel_section_parses_when_complete() {
    let root = crate::tmp::unique("config-leak-sentinel-parse");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[leak_sentinel]\nsample_interval_secs = 60\nwindow_secs = 1800\nslope_limit_mib_per_hour = 100\ncooldown_secs = 3600\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        store.config().leak_sentinel,
        Some(LeakSentinelPrefs {
            sample_interval_secs: 60,
            window_secs: 1800,
            slope_limit_mib_per_hour: 100,
            cooldown_secs: 3600,
        }),
        "四键齐 → 哨兵启用"
    );
    assert!(store.warnings().is_empty(), "齐键不应记 warning");
}

#[test]
fn leak_sentinel_absent_is_silent_and_partial_disables_with_warning() {
    // 段头缺席：静默 None（哨兵不启动，不是告警）
    let root = crate::tmp::unique("config-leak-sentinel-absent");
    let profile_absent = profile(&root, "dad");
    fs::create_dir_all(profile_absent.dir()).unwrap();
    fs::write(
        profile_absent.config_path(),
        "version = 5\n[theme]\nmode = \"Ocean\"\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile_absent).unwrap();
    assert_eq!(
        store.config().leak_sentinel,
        None,
        "无 [leak_sentinel] 段 → 哨兵不启动"
    );
    assert!(store.warnings().is_empty(), "缺席应静默");
    // 段头有而键不齐：warning + 不启动（非负整数字）
    let root = crate::tmp::unique("config-leak-sentinel-partial");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "[leak_sentinel]\nwindow_secs = 1800\nsample_interval_secs = soon\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(store.config().leak_sentinel, None, "缺键段不启动");
    let joined = store.warnings().join("\n");
    assert!(
        joined.contains("不是非负整数"),
        "非整数值应记 warning：{joined}"
    );
    assert!(
        joined.contains("泄漏哨兵配置不完整"),
        "段丢弃应记 warning：{joined}"
    );
}

#[test]
fn parental_q9_policy_defaults_match_signed_terms() {
    // 00 §B.1 Q9 终签（2026-11-27）：总开关默认关 + 60min/日 + 周末 10:00-21:00
    let policy = ParentalPrefs::q9_policy();
    assert!(!policy.enabled, "总开关默认关闭");
    assert_eq!(policy.daily_limit_minutes, 60, "初始 60min/日");
    assert_eq!(
        (policy.weekend_start_minutes, policy.weekend_end_minutes),
        (600, 1260),
        "周末时段 10:00-21:00（当日分钟数）"
    );
    // 生效口：段缺席 → 回落终签默认（自备默认值的唯一收口）
    let root = crate::tmp::unique("config-parental-fallback");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(store.config().parental, None, "段缺席=None");
    assert!(store.warnings().is_empty(), "缺席应静默");
    assert_eq!(
        store.config().parental_policy(),
        policy,
        "parental_policy() 缺席回落 q9_policy"
    );
}

#[test]
fn parental_section_parses_when_complete() {
    let root = crate::tmp::unique("config-parental-parse");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n[parental]\nenabled = true\ndaily_limit_minutes = 90\nweekend_start_minutes = 540\nweekend_end_minutes = 1320\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        store.config().parental,
        Some(ParentalPrefs {
            enabled: true,
            daily_limit_minutes: 90,
            weekend_start_minutes: 540,
            weekend_end_minutes: 1320,
        }),
        "四键齐 → 显式配置"
    );
    assert!(store.warnings().is_empty(), "齐键不应记 warning");
}

#[test]
fn parental_partial_fills_signed_defaults_with_named_warning() {
    // 段头在场即显式配置：缺键取终签默认值，warning 点名缺了哪些键（透明披露）
    let root = crate::tmp::unique("config-parental-partial");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(profile.config_path(), "[parental]\nenabled = true\n").unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        store.config().parental,
        Some(ParentalPrefs {
            enabled: true,
            daily_limit_minutes: 60,
            weekend_start_minutes: 600,
            weekend_end_minutes: 1260,
        }),
        "缺键取终签初始值而非丢弃整段"
    );
    let joined = store.warnings().join("\n");
    assert!(
        joined.contains("daily_limit_minutes")
            && joined.contains("weekend_start_minutes")
            && joined.contains("weekend_end_minutes"),
        "warning 应点名取过默认的键：{joined}"
    );
}

#[test]
fn parental_invalid_values_fall_back_to_defaults_with_warning() {
    let root = crate::tmp::unique("config-parental-invalid");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "[parental]\nenabled = maybe\ndaily_limit_minutes = many\nweekend_start_minutes = 2000\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        store.config().parental.unwrap(),
        ParentalPrefs::q9_policy(),
        "非法值各键回退终签默认（structural 非法≠丢弃整段）"
    );
    let joined = store.warnings().join("\n");
    assert!(
        joined.contains("不是布尔"),
        "非法 bool 应 warning：{joined}"
    );
    assert!(
        joined.contains("不是非负整数"),
        "非法 u32 应 warning：{joined}"
    );
    assert!(
        joined.contains("不是当日分钟数"),
        "越界分钟数应 warning：{joined}"
    );
}

#[test]
fn save_parental_prefs_round_trips_and_preserves_sections() {
    let root = crate::tmp::unique("config-parental-roundtrip");
    let profile = profile(&root, "kid");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n# 保留注释\n[network]\nserver_url = \"http://nas:47850\"\n\n[parental]\nenabled = false # 旧值\ndaily_limit_minutes = 30\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    let expected = ParentalPrefs {
        enabled: true,
        daily_limit_minutes: 120,
        weekend_start_minutes: 480,
        weekend_end_minutes: 1200,
    };
    store.save_parental_prefs(expected).unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert_eq!(source.matches("enabled =").count(), 1, "重复键应收敛");
    assert!(source.contains("enabled = true"));
    assert!(source.contains("daily_limit_minutes = 120"));
    assert!(source.contains("weekend_start_minutes = 480"));
    assert!(source.contains("weekend_end_minutes = 1200"));
    // 其余键/节原文保留
    assert!(source.contains("# 保留注释"));
    assert!(source.contains("server_url = \"http://nas:47850\""));
    let reloaded = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        reloaded.config().parental,
        Some(expected),
        "重载后应读回新值"
    );
    assert!(
        reloaded.warnings().is_empty(),
        "save 后 warnings 清空；重载无 warning：{:?}",
        reloaded.warnings()
    );
}

#[test]
fn save_parental_prefs_appends_missing_section() {
    let root = crate::tmp::unique("config-parental-append");
    let profile = profile(&root, "kid");
    let mut store = ConfigStore::load(&profile).unwrap();
    store
        .save_parental_prefs(ParentalPrefs {
            enabled: true,
            daily_limit_minutes: 60,
            weekend_start_minutes: 600,
            weekend_end_minutes: 1260,
        })
        .unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert!(source.contains("[parental]"), "缺节时应追加 [parental] 节");
    assert!(source.contains("enabled = true"));
    let reloaded = ConfigStore::load(&profile).unwrap();
    assert!(
        reloaded.config().parental.unwrap().enabled,
        "追加节不得破坏 theme 段（外观仍可读回）"
    );
    assert_eq!(
        reloaded.config().appearance,
        store.config().appearance,
        "缺文件起步时 appearance 保持 Profile 缺省"
    );
}

#[test]
fn save_reader_prefs_round_trips_and_preserves_sections() {
    let root = crate::tmp::unique("config-reader-roundtrip");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "version = 5\n# 保留注释\n[network]\nserver_url = \"http://nas:47850\"\n\n[tts]\nrate = 1.25\nvolume = 0.8\n\n[book]\nfont_size = 12 # 旧值\nline_height = 1.2\nmargin_ratio = 0.0\ntheme = \"light\"\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    let expected = ReaderPrefs {
        font_size: 24.0,
        line_height: 1.8,
        margin_ratio: 0.15,
        theme: "sepia".to_string(),
    };
    store.save_reader_prefs(expected.clone()).unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert_eq!(source.matches("font_size =").count(), 1, "重复键应收敛");
    assert!(source.contains("font_size = 24"));
    assert!(source.contains("line_height = 1.8"));
    assert!(source.contains("margin_ratio = 0.15"));
    assert!(source.contains("theme = \"sepia\""));
    // 其余键/节原文保留
    assert!(source.contains("# 保留注释"));
    assert!(source.contains("server_url = \"http://nas:47850\""));
    assert!(source.contains("rate = 1.25"));
    assert!(source.contains("volume = 0.8"));
    assert_eq!(
        ConfigStore::load(&profile).unwrap().config().reader,
        Some(expected),
        "重载后应读回新值（[tts] 不受影响）"
    );
    assert!(
        store.config().tts.is_some(),
        "save_reader 不动内存 tts 快照"
    );
}

#[test]
fn save_reader_and_tts_prefs_append_missing_sections() {
    let root = crate::tmp::unique("config-reader-tts-append");
    let profile = profile(&root, "dad");
    let mut store = ConfigStore::load(&profile).unwrap();
    store
        .save_reader_prefs(ReaderPrefs {
            font_size: 18.0,
            line_height: 1.6,
            margin_ratio: 0.05,
            theme: "dark".to_string(),
        })
        .unwrap();
    store
        .save_tts_prefs(TtsPrefs {
            rate: 1.0,
            volume: 0.6,
        })
        .unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert!(source.contains("[book]"), "缺节时应追加 [book] 节");
    assert!(source.contains("font_size = 18"));
    assert!(source.contains("theme = \"dark\""));
    assert!(source.contains("[tts]"), "缺节时应追加 [tts] 节");
    assert!(source.contains("rate = 1"));
    assert!(source.contains("volume = 0.6"));
    let reloaded = ConfigStore::load(&profile).unwrap();
    assert_eq!(
        reloaded.config().reader.unwrap().font_size,
        18.0,
        "追加节不得破坏 theme 段（外观仍可读回）"
    );
    assert_eq!(
        reloaded.config().appearance,
        store.config().appearance,
        "缺文件起步时 appearance 保持 Profile 缺省"
    );
    assert_eq!(
        reloaded.config().tts,
        Some(TtsPrefs {
            rate: 1.0,
            volume: 0.6
        })
    );
}

#[test]
fn save_tts_prefs_rewrites_only_its_own_keys() {
    let root = crate::tmp::unique("config-tts-rewrite");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    fs::write(
        profile.config_path(),
        "[book]\nfont_size = 20\nline_height = 1.5\nmargin_ratio = 0.1\ntheme = \"dark\"\n\n[tts]\nrate = 0.5\nvolume = 1.0\nvoice = \"custom\"\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    store
        .save_tts_prefs(TtsPrefs {
            rate: 2.0,
            volume: 0.0,
        })
        .unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert!(source.contains("rate = 2"));
    assert!(source.contains("volume = 0"));
    // 同节未知键原文保留（不是本批拥有的键不删）
    assert!(source.contains("voice = \"custom\""));
    // [book] 段不动
    assert!(source.contains("font_size = 20"));
    assert_eq!(
        ConfigStore::load(&profile).unwrap().config().tts,
        Some(TtsPrefs {
            rate: 2.0,
            volume: 0.0
        })
    );
    assert!(
        store.config().reader.is_some(),
        "save_tts 不动内存 reader 快照"
    );
}
