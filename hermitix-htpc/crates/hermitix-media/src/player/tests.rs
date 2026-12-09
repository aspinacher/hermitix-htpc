#![cfg(test)]
#[allow(unused_imports)]
use super::discover::*;
#[allow(unused_imports)]
use super::play::*;
#[allow(unused_imports)]
use super::session::*;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::client::{MediaClient, MediaError};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::process::Stdio;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::time::Duration;
#[allow(unused_imports)]
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[allow(unused_imports)]
use tokio::process::{Child, ChildStdin, Command};
#[allow(unused_imports)]
use tokio::task::JoinHandle;

#[allow(unused_imports)]
use super::*;

/// ⑳轮（Q-P21）：音量步进纯函数（正例 + 反例：越界夹边，禁带非法值进 mpv）。
#[test]
fn volume_after_delta_clamps_to_range() {
    // 正例：±5 步进。
    assert_eq!(volume_after_delta(50, 1), 55);
    assert_eq!(volume_after_delta(50, -1), 45);
    // 反例①：上界夹 100（禁 105 进 mpv）。
    assert_eq!(volume_after_delta(98, 1), 100);
    // 反例②：下界夹 0（禁负值进 mpv）。
    assert_eq!(volume_after_delta(3, -1), 0);
    // 反例③：当前值越界 → 先夹再步进（禁把非法当前值带进结果）。
    assert_eq!(volume_after_delta(200, 0), 100);
    assert_eq!(volume_after_delta(-10, 0), 0);
}

/// ㉕轮（Q-P38）：property 变化事件分类（正例）+ 不误判（反例）。
#[test]
fn parse_ipc_response_classifies_property_change_event() {
    use super::session::parse_ipc_response;
    // 正例：property-change 事件 → 新形态（按名 + 值）。
    match parse_ipc_response(r#"{"event":"property-change","name":"fullscreen","data":true}"#) {
        IpcResponse::PropertyChange { name, data } => {
            assert_eq!(name, "fullscreen");
            assert_eq!(data, serde_json::Value::from(true));
        }
        other => panic!("应判为 PropertyChange，实得 {other:?}"),
    }
    // 反例①：其它事件仍是 `Event`（**不改**既有语义）。
    assert_eq!(
        parse_ipc_response(r#"{"event":"seek"}"#),
        IpcResponse::Event("seek".to_string())
    );
    // 反例②：property-change **缺 name** → 仍判 `Event`（禁误判为 property 变化）。
    assert_eq!(
        parse_ipc_response(r#"{"event":"property-change"}"#),
        IpcResponse::Event("property-change".to_string())
    );
    // 反例③：property **回包**（顶层 request_id + data）**不**误判为事件。
    assert_eq!(
        parse_ipc_response(r#"{"data":12.5,"request_id":7}"#),
        IpcResponse::Property {
            request_id: 7,
            data: serde_json::Value::from(12.5),
        }
    );
}

/// ㉕轮（Q-P38）：按名观察槽（同名覆盖为最新值；未订阅 → None）。
#[test]
fn watch_slot_keeps_latest_value_by_name() {
    use super::property::{fill_watch_slot, watch_slot_value, PropertyWatchSlots};
    let slots: PropertyWatchSlots = Arc::new(Mutex::new(std::collections::HashMap::new()));
    // 未订阅 → None（**未知**，禁猜）。
    assert_eq!(watch_slot_value(&slots, "fullscreen"), None);
    fill_watch_slot(&slots, "fullscreen", serde_json::Value::from(false));
    assert_eq!(
        watch_slot_value(&slots, "fullscreen"),
        Some(serde_json::Value::from(false))
    );
    // 同名覆盖 → 最新值。
    fill_watch_slot(&slots, "fullscreen", serde_json::Value::from(true));
    assert_eq!(
        watch_slot_value(&slots, "fullscreen"),
        Some(serde_json::Value::from(true))
    );
}

fn sample_play() -> PlayResponse {
    PlayResponse {
        url: "https://s3.example.com/bucket/key?X-Amz-Signature=SECRET".into(),
        proxy_url: "/api/media/m1/stream".into(),
        expires_at: Some("2026-11-28T12:00:00Z".into()),
        transcode_available: true,
        transcode_profile: Some("universal-mp4".into()),
    }
}

// ---------- mpv 候选链 ----------

/// 优先级：env 覆盖 > 常见安装目录 > PATH（旧仓口径平移）。
#[test]
fn resolve_chain_priority() {
    let common = vec![PathBuf::from("/opt/mpv/mpv"), PathBuf::from("/common/mpv")];
    // PATH 分隔符按平台分流（Windows=';'）；此处用 ';'（win32 CI 口径）。
    // 1) env 覆盖最高（连存在性都不验——显式指定即信任）。
    let got = resolve_mpv_chain(
        Some("/custom/mpv"),
        &common,
        Some("/usr/bin;/bin"),
        &["mpv".into()],
        |_| true,
    );
    assert_eq!(got, Some(PathBuf::from("/custom/mpv")));

    // 2) 常见安装目录命中优先于 PATH。
    let got = resolve_mpv_chain(None, &common, Some("/usr/bin;/bin"), &["mpv".into()], |p| {
        p == Path::new("/common/mpv") || p == Path::new("/bin/mpv")
    });
    assert_eq!(got, Some(PathBuf::from("/common/mpv")));

    // 3) 常见目录全不中 → PATH 首个命中。
    let got = resolve_mpv_chain(None, &common, Some("/usr/bin;/bin"), &["mpv".into()], |p| {
        p == Path::new("/bin/mpv")
    });
    assert_eq!(got, Some(PathBuf::from("/bin/mpv")));

    // 4) 全不中 → None（上层报「未安装」）。
    let got = resolve_mpv_chain(
        None,
        &common,
        Some("/usr/bin;/bin"),
        &["mpv".into()],
        |_| false,
    );
    assert_eq!(got, None);
}

/// env 覆盖的空白/空串回落下一级（防 HERMITIX_MPV="" 误判为已配置）。
#[test]
fn env_override_blank_falls_through() {
    let got = resolve_mpv_chain(Some("   "), &[], Some("/bin"), &["mpv".into()], |p| {
        p == Path::new("/bin/mpv")
    });
    assert_eq!(got, Some(PathBuf::from("/bin/mpv")));
}

/// PATH 顺序 + 多 exe 名顺序（Windows 三后缀按序）。
#[test]
fn find_in_path_order() {
    // 目录顺序优先：/a 缺失、/b 命中。
    let names = vec!["mpv.exe".to_string(), "mpv.com".to_string()];
    let got = find_in_path(Some(r"C:/a;C:/b"), &names, |p| {
        p == Path::new(r"C:/b/mpv.exe")
    });
    assert_eq!(got, Some(PathBuf::from(r"C:/b/mpv.exe")));
    // 同目录内 exe 名顺序：.exe 缺失 → .com 命中。
    let got = find_in_path(Some(r"C:/mpv"), &names, |p| {
        p == Path::new(r"C:/mpv/mpv.com")
    });
    assert_eq!(got, Some(PathBuf::from(r"C:/mpv/mpv.com")));
    assert_eq!(find_in_path(None, &names, |_| true), None);
    assert_eq!(find_in_path(Some(""), &names, |_| true), None);
}

/// 常见安装目录覆盖 winget/scoop 六探测点（旧仓实测口径）。
#[test]
fn common_candidates_windows_paths() {
    let cs = common_candidates(
        Some(r"C:/Program Files"),
        Some(r"C:/Program Files (x86)"),
        Some(r"C:/Users/u/AppData/Local"),
        Some(r"C:/Users/u"),
    );
    assert!(cs.contains(&PathBuf::from(r"C:/Program Files/MPV Player/mpv.exe")));
    assert!(cs.contains(&PathBuf::from(r"C:/Program Files/mpv/mpv.exe")));
    assert!(cs.contains(&PathBuf::from(r"C:/Program Files (x86)/mpv/mpv.exe")));
    assert!(cs.contains(&PathBuf::from(
        r"C:/Users/u/AppData/Local/Microsoft/WinGet/Links/mpv.exe"
    )));
    assert!(cs.contains(&PathBuf::from(r"C:/Users/u/scoop/apps/mpv/current/mpv.exe")));
    assert!(cs.len() >= 6);
}

// ---------- token 拼装与直链选择 ----------

/// `?token=` / `&token=` 二分支（proxy_url 可能已带 profile 查询）。
#[test]
fn append_query_token_branches() {
    assert_eq!(
        append_query_token("/api/media/m1/stream", "abc"),
        "/api/media/m1/stream?token=abc"
    );
    assert_eq!(
        append_query_token("/api/media/m1/stream?profile=hls", "abc"),
        "/api/media/m1/stream?profile=hls&token=abc"
    );
}

/// proxy_url 相对路径拼 base_url + token 优行；无 token 回落 presign；presign 禁拼 token。
#[test]
fn choose_play_url_policy() {
    let play = sample_play();
    let picked = choose_play_url(&play, Some("tok-123"), "http://127.0.0.1:47850/");
    assert!(picked.via_proxy);
    // 服务端 proxy_url 是相对路径（MediaEndpoints.java:390），必须拼 base_url。
    assert_eq!(
        picked.url,
        "http://127.0.0.1:47850/api/media/m1/stream?token=tok-123"
    );

    // HLS 转码场景：proxy_url 已带 ?profile= → token 走 & 分支。
    let hls = PlayResponse {
        proxy_url: "/api/media/m1/stream?profile=universal-mp4".into(),
        ..sample_play()
    };
    assert_eq!(
        choose_play_url(&hls, Some("tok-123"), "http://h:47850").url,
        "http://h:47850/api/media/m1/stream?profile=universal-mp4&token=tok-123"
    );

    // 空/空白 token 视同无 → presign 直链（禁拼 token）。
    let picked = choose_play_url(&play, Some("  "), "http://h:47850");
    assert!(!picked.via_proxy);
    assert_eq!(picked.url, play.url);

    let picked = choose_play_url(&play, None, "http://h:47850");
    assert!(!picked.via_proxy);
    assert_eq!(picked.url, play.url);
    assert!(!picked.url.contains("token="));
    assert!(picked.url.contains("X-Amz-Signature=SECRET"));
}

/// via_proxy 判据与 choose_play_url 汇合（D17 回归）：None/空白 token 两侧同报
/// 「不经代理」（回落 presign 直链），非空 token 两侧同报 true——读写同判据。
/// MpvSession 无法单测构造（私有字段 + spawn 真实进程），判据函数化后其调用点
/// 由本测试经纯函数层覆盖（组装函数自守范式）。
#[test]
fn via_proxy_predicate_joins_choose_play_url() {
    let play = sample_play();
    for token in [None, Some(""), Some("   "), Some("\t\n")] {
        let picked = choose_play_url(&play, token, "http://h:47850");
        assert_eq!(
            picked.via_proxy,
            token.is_some_and(usable_token),
            "token={token:?}：choose_play_url 与 usable_token 判据必须一致"
        );
        if !picked.via_proxy {
            assert_eq!(picked.url, play.url, "不经代理=presign 直链");
            assert!(!picked.url.contains("token="), "不经代理时禁拼 token");
        }
    }
    let picked = choose_play_url(&play, Some("tok-123"), "http://h:47850");
    assert!(picked.via_proxy && picked.url.contains("token=tok-123"));
}

/// proxy_url 归一：相对路径拼 base；绝对地址原样。
#[test]
fn resolve_proxy_url_join() {
    assert_eq!(
        resolve_proxy_url("http://h:47850/", "/api/media/m1/stream"),
        "http://h:47850/api/media/m1/stream"
    );
    assert_eq!(
        resolve_proxy_url("http://h:47850", "api/media/m1/stream"),
        "http://h:47850/api/media/m1/stream"
    );
    assert_eq!(
        resolve_proxy_url("http://h:47850", "https://other/x?token=y"),
        "https://other/x?token=y"
    );
}

// ---------- mpv 参数装配 ----------

/// 全要素装配矩阵（续播/音轨/字幕/标题/profile/force-window + 旧仓固定项）。
#[test]
fn mpv_args_matrix() {
    let args = build_mpv_args(&MpvLaunch {
        start_secs: Some(95.0),
        title: Some("片名".into()),
        profile: Some("fast".into()),
        hwdec: Some("no".into()),
        force_window: true,
        subtitle_track: Some(2),
        audio_track: Some(1),
    });
    assert!(args.contains(&"--force-media-title=片名".to_string()));
    assert!(args.contains(&"--force-window".to_string()));
    assert!(args.contains(&"--profile=fast".to_string()));
    assert!(args.contains(&"--start=95".to_string()));
    assert!(args.contains(&"--sid=2".to_string()));
    assert!(args.contains(&"--aid=1".to_string()));
    assert!(args.contains(&"--hwdec=no".to_string()));
    // 旧仓 player.rs 同款固定项。
    assert!(args.contains(&"--cache-secs=10".to_string()));
    assert!(args.contains(&"--demuxer-max-bytes=50M".to_string()));
    assert!(args.contains(&"--demuxer-readahead-secs=3".to_string()));
    assert!(args.contains(&"--network-timeout=10".to_string()));
    assert!(args.contains(&"--stream-lavf-o=reconnect_streamed=1".to_string()));
    // 无续播/无音轨时不出现对应参数（None=不显式指定）。
    assert!(
        !args.iter().any(|a| a.starts_with("--http-header-fields")),
        "proxy token 走 URL query，禁 Authorization 头残留"
    );
}

/// 默认装配：hwdec 缺省 auto-safe；start 缺省/<=0 不出现（从头播）。
#[test]
fn mpv_args_defaults() {
    let args = build_mpv_args(&MpvLaunch::default());
    assert!(args.contains(&"--hwdec=auto-safe".to_string()));
    assert!(!args.iter().any(|a| a.starts_with("--start=")));
    assert!(!args.iter().any(|a| a.starts_with("--force-window")));
    assert!(!args.iter().any(|a| a.starts_with("--profile=")));
    // start=0 属于「从头播」，不产生参数（过滤 >0）。
    let args0 = build_mpv_args(&MpvLaunch {
        start_secs: Some(0.0),
        ..Default::default()
    });
    assert!(!args0.iter().any(|a| a.starts_with("--start=")));
}

// ---------- 续播解析（旧仓算法平移） ----------

/// mpv stdout 进度行样例（AV: hh:mm:ss / mm:ss）。
#[test]
fn parse_av_samples() {
    assert_eq!(
        parse_av("AV: 00:00:09 / 00:00:10 (99%) A-V: 0.000 Cache: 0.0s"),
        Some((9.0, 10.0))
    );
    assert_eq!(parse_av("AV: 01:30 / 05:00 (30%)"), Some((90.0, 300.0)));
    assert_eq!(parse_av("AV: 00:00 / 00:00 (0%)"), Some((0.0, 0.0)));
    // 非 AV 行/坏行 → None（不炸）。
    assert_eq!(parse_av("Playing: x.mkv"), None);
    assert_eq!(parse_av("AV: garbage"), None);
    assert_eq!(parse_hms("90"), Some(90.0));
    assert_eq!(parse_hms("01:02:03"), Some(3723.0));
    assert_eq!(parse_hms("bad"), None);
}

// ---------- presign 到期判定（§9-13 联调项：判定层先落地） ----------

/// expires_at 解析 + needs_renew 边界组合（到期前 5 分钟重取；无/坏值不重取）。
#[test]
fn expires_at_renew_boundaries() {
    assert_eq!(
        parse_expires_at_epoch(Some("2026-11-28T12:00:00Z")),
        Some(
            chrono::DateTime::parse_from_rfc3339("2026-11-28T12:00:00Z")
                .unwrap()
                .timestamp()
        )
    );
    assert_eq!(parse_expires_at_epoch(None), None);
    assert_eq!(parse_expires_at_epoch(Some("not-a-time")), None);

    let base = parse_expires_at_epoch(Some("2026-11-28T12:00:00Z")).unwrap();
    // 到期前 6 分钟：不重取；前 4 分钟：重取；已过期：重取。
    assert!(!crate::downloads::link_needs_renew(Some(base), base - 360));
    assert!(crate::downloads::link_needs_renew(Some(base), base - 240));
    assert!(crate::downloads::link_needs_renew(Some(base), base + 1));
    // 无 expires_at（None）：不触发重取。
    assert!(!crate::downloads::link_needs_renew(None, base));
}

/// MpvLaunch 默认值：全 None + 无 force_window（从头播 + 默认绑定）。
#[test]
fn mpv_launch_default() {
    let l = MpvLaunch::default();
    assert_eq!(
        l,
        MpvLaunch {
            start_secs: None,
            title: None,
            profile: None,
            hwdec: None,
            force_window: false,
            subtitle_track: None,
            audio_track: None,
        }
    );
}

/// FM-MED-28/14/25 前置：mpv JSON IPC 命令构造（纯函数正例：set/seek/quit 各形态）。
#[test]
fn mpv_command_json_builds_expected_shapes() {
    let set_speed = super::session::mpv_command_json("set", &["speed", "1.5"]);
    assert_eq!(set_speed["command"][0], "set");
    assert_eq!(set_speed["command"][1], "speed");
    assert_eq!(set_speed["command"][2], "1.5");
    let seek = super::session::mpv_command_json("seek", &["90.5", "absolute"]);
    assert_eq!(seek["command"][1], "90.5");
    assert_eq!(seek["command"][2], "absolute");
    let quit = super::session::mpv_command_json("quit", &[]);
    assert_eq!(quit["command"][0], "quit");
    assert!(quit["command"].get(1).is_none());
}

/// FM-MED-28 反例：非法倍速被 mpv_command_json 层拒绝（0.5~2.0 之外）。
#[test]
fn set_speed_rejects_out_of_range() {
    assert!(super::session::validate_speed(1.5).is_ok());
    assert!(super::session::validate_speed(0.5).is_ok());
    assert!(super::session::validate_speed(0.4).is_err());
    assert!(super::session::validate_speed(2.1).is_err());
    assert!(super::session::validate_speed(-1.0).is_err());
}

/// FM-MED-14 反例：负轨索引被拒绝（轨索引非负）。
#[test]
fn set_tracks_rejects_negative_index() {
    assert!(super::session::validate_track_index(Some(0)).is_ok());
    assert!(super::session::validate_track_index(Some(3)).is_ok());
    assert!(super::session::validate_track_index(None).is_ok());
    assert!(super::session::validate_track_index(Some(-1)).is_err());
}

/// MED-28/14 响应处理：parse_ipc_response 四形态正例（Success/Error/Event/非 JSON）。
#[test]
fn parse_ipc_response_classifies_four_shapes() {
    use super::session::parse_ipc_response;
    use super::session::IpcResponse;
    assert_eq!(
        parse_ipc_response(r#"{"error":"success"}"#),
        IpcResponse::Success
    );
    assert_eq!(
        parse_ipc_response(r#"{"error":"invalid parameter"}"#),
        IpcResponse::Error("invalid parameter".into())
    );
    assert_eq!(
        parse_ipc_response(r#"{"event":"seek"}"#),
        IpcResponse::Event("seek".into())
    );
    assert_eq!(
        parse_ipc_response("AV: 00:00:09 / 00:00:10 (99%)"),
        IpcResponse::NotJson
    );
}

/// MED-28/14 响应处理反例：JSON 但无 error/event 键（如 get_property 回包）→ NotJson
///（当前分类器只认 error/event 两键；get_property 结果路由归后续批次）。
#[test]
fn parse_ipc_response_json_without_known_keys_is_not_json() {
    use super::session::parse_ipc_response;
    use super::session::IpcResponse;
    assert_eq!(parse_ipc_response(r#"{"data": 42}"#), IpcResponse::NotJson);
}

/// FM-MED-04 续播起点判据三态（纯函数）：
/// 正例=正常进度起播；反例一=无进度从头播；反例二=已看透（≥90%）从头播。
#[test]
fn resume_start_secs_covers_three_states() {
    assert_eq!(
        super::session::resume_start_secs(0, Some(600)),
        None,
        "无进度=从头播"
    );
    assert_eq!(
        super::session::resume_start_secs(-5, Some(600)),
        None,
        "负进度=从头播"
    );
    assert_eq!(
        super::session::resume_start_secs(90, Some(600)),
        Some(90.0),
        "正常进度=续播"
    );
    assert_eq!(
        super::session::resume_start_secs(540, Some(600)),
        None,
        "已看透（540/600=90%）=从头播"
    );
    assert_eq!(
        super::session::resume_start_secs(600, Some(600)),
        None,
        "播完=从头播"
    );
    // duration 未知（服务端未回传）→ 有进度即续播（不做 90% 判定，禁臆造时长）。
    assert_eq!(super::session::resume_start_secs(90, None), Some(90.0));
}

/// 换链 IPC 命令形状（正例）：loadfile + url + replace（mpv 标准 JSON IPC）。
/// 形状断言为纯函数层（MpvSession 私有字段不可外部构造，见 via_proxy_predicate 注释口径）。
#[test]
fn loadfile_replace_command_shape() {
    let cmd = super::session::mpv_command_json("loadfile", &["http://h/stream?token=t", "replace"]);
    assert_eq!(cmd["command"][0], "loadfile");
    assert_eq!(cmd["command"][1], "http://h/stream?token=t");
    assert_eq!(cmd["command"][2], "replace", "replace 标志=播放不中断换链");
}

/// FM-MED-28 倍速档位集合（唯一真相）：覆盖 F4 区间端点 0.5/2.0 + 常用档；
/// 且每档位都过域层合法性判据（validate_speed），禁出现越界档。
#[test]
fn speed_levels_cover_range_and_pass_validation() {
    let levels = super::session::speed_levels();
    assert!(
        levels.contains(&0.5) && levels.contains(&2.0),
        "档位集合须覆盖 F4 区间端点 0.5~2.0"
    );
    for level in levels {
        assert!(
            super::session::validate_speed(*level).is_ok(),
            "档位 {level} 须过域层合法性判据"
        );
    }
    // 1.0 为默认档（原型 P8 显示 1.0×）。
    assert!(levels.contains(&1.0), "默认档 1.0 须在集合内");
}

/// ⑤步：暂停/继续的 JSON IPC 命令形状（正例两态）。
/// 沿用域内 JSON IPC（set_speed/set_tracks 同通道），禁用音乐域的文本 IPC 形态。
#[test]
fn pause_command_shape_uses_json_ipc() {
    let pause = super::session::mpv_command_json("set", &["pause", "yes"]);
    assert_eq!(pause["command"][0], "set");
    assert_eq!(pause["command"][1], "pause");
    assert_eq!(pause["command"][2], "yes", "暂停=set pause yes");
    let resume = super::session::mpv_command_json("set", &["pause", "no"]);
    assert_eq!(resume["command"][2], "no", "继续=set pause no");
}

/// ⑧步：相对跳转目标判据（F4 §6.2 底部栏 -10s/+10s）。
/// 正例：+10s / -10s；反例：位置未知 / 已到边界禁空转 / 时长未知只钳下界 / 下界钳制。
#[test]
fn seek_relative_target_covers_bounds_and_guards() {
    let f = super::seek_relative_target;
    // 正例①：位置 90s / 总 600s，+10s → 100。
    assert_eq!(f(Some(90), Some(600), 10), Some(100.0));
    // 正例②：-10s → 80。
    assert_eq!(f(Some(90), Some(600), -10), Some(80.0));
    // 正例③：下界钳制（位置 5s，-10s → 0，禁负数）。
    assert_eq!(f(Some(5), Some(600), -10), Some(0.0));
    // 正例④：上界钳制（位置 595s，+10s → 600）。
    assert_eq!(f(Some(595), Some(600), 10), Some(600.0));
    // 反例①：位置未知 → None（禁猜位置）。
    assert_eq!(f(None, Some(600), 10), None);
    // 反例②：已到上界 → None（禁空转 seek）。
    assert_eq!(f(Some(600), Some(600), 10), None);
    // 反例③：delta=0 → None（禁空转 seek）。
    assert_eq!(f(Some(90), Some(600), 0), None);
    // 反例④：时长未知 → 只钳下界（位置 5s，-10s → 0；位置 90s，+10s → 100）。
    assert_eq!(f(Some(5), None, -10), Some(0.0));
    assert_eq!(f(Some(90), None, 10), Some(100.0));
}

/// ⑫轮（Q-P16）：property 回包分类（正例=带 request_id + data → Property；
/// 反例=旧口径落 NotJson 被丢弃的形态已被覆盖）。
#[test]
fn parse_ipc_response_classifies_property_reply() {
    use super::session::parse_ipc_response;
    use super::session::IpcResponse;
    // 正例①：数值 data。
    assert_eq!(
        parse_ipc_response(r#"{"data":12.5,"request_id":7}"#),
        IpcResponse::Property {
            request_id: 7,
            data: serde_json::json!(12.5),
        }
    );
    // 正例②：字符串 data（property 名/值可为字符串）。
    assert_eq!(
        parse_ipc_response(r#"{"data":"video","request_id":8}"#),
        IpcResponse::Property {
            request_id: 8,
            data: serde_json::json!("video"),
        }
    );
    // 反例：命令响应也带 request_id（无 data 键）→ 仍判 Success（禁误判为 property）。
    assert_eq!(
        parse_ipc_response(r#"{"error":"success","request_id":1}"#),
        IpcResponse::Success
    );
}

/// MED-28 响应正例补充：error=success 带附加字段（request_id 等）仍判 Success。
#[test]
fn parse_ipc_response_success_with_extra_fields() {
    use super::session::parse_ipc_response;
    use super::session::IpcResponse;
    assert_eq!(
        parse_ipc_response(r#"{"error":"success","request_id":1}"#),
        IpcResponse::Success
    );
}
