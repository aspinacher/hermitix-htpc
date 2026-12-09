#![cfg(test)]
//! 配置层 **[network] 段**测试（rule-22 按主题拆分；母册 `tests.rs` 留指针）。
//!
//! 覆盖：`server_url` 解析/写回/缺节追加 + **⑳轮 `bandwidth_limit_kbps`**（下载限速）
//! 解析/写回/非法值（禁猜值）+ **只动本键**（`server_url` 原文保留）。

use super::store::*;
use crate::profile::Profile;
use std::fs;
use std::path::Path;

fn profile(root: &Path, name: &str) -> Profile {
    Profile::with_root(root, name).unwrap()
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

/// ⑳轮（Q-P27）：下载限速键（`[network] bandwidth_limit_kbps`）三态——
/// 解析 / 写回 / 非法值（禁猜值）+ **只动本键**（server_url 原文保留）。
#[test]
fn bandwidth_limit_kbps_parses_and_round_trips() {
    let root = crate::tmp::unique("config-bandwidth");
    let profile = profile(&root, "dad");
    fs::create_dir_all(profile.dir()).unwrap();
    // 缺省 → None（未配置 = 不限速）。
    assert_eq!(
        ConfigStore::load(&profile)
            .unwrap()
            .config()
            .download_bandwidth_limit_kbps,
        None
    );
    // 解析：注释截断 + 空白容忍。
    fs::write(
        profile.config_path(),
        "version = 5\n[network]\nserver_url = 'http://nas:47850'\nbandwidth_limit_kbps = 2048 # 2Mbps\n",
    )
    .unwrap();
    let mut store = ConfigStore::load(&profile).unwrap();
    assert_eq!(store.config().download_bandwidth_limit_kbps, Some(2048));
    // 写回：只动本键，server_url 原文保留。
    store
        .save_download_bandwidth_limit_kbps(Some(1024))
        .unwrap();
    let source = fs::read_to_string(profile.config_path()).unwrap();
    assert!(source.contains("bandwidth_limit_kbps = 1024"), "{}", source);
    assert!(
        source.contains("server_url = 'http://nas:47850'"),
        "{}",
        source
    );
    assert_eq!(
        ConfigStore::load(&profile)
            .unwrap()
            .config()
            .download_bandwidth_limit_kbps,
        Some(1024)
    );
    // 反例：非法值 → 按未配置处理（禁猜值）+ 警告。
    fs::write(
        profile.config_path(),
        "[network]\nbandwidth_limit_kbps = abc\n",
    )
    .unwrap();
    let store = ConfigStore::load(&profile).unwrap();
    assert_eq!(store.config().download_bandwidth_limit_kbps, None);
    assert!(!store.warnings().is_empty(), "非法值应产出警告（不静默）");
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
