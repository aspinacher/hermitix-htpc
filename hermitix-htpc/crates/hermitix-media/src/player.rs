//! player（M3-b 执行侧）：mpv 外挂进程播放（02 选型表行 15 沿用既有资产）。
//!
//! 契约锚点：`POST /api/media/{id}/play` → presign/proxy_url（04 §4.1 MEDIA-26）；
//! **mpv 无法带 Bearer → proxy_url 拼 `?token=`**（AuthFlow.java:40-46）；
//! presign TTL 与过期重取握手属 §9-13 联调项【缺口】（本模块实现 needs_renew 检查
//! 与重调 play 的循环，热替换时序待联调）。
//! xtask B1 机校：**禁 libmpv import**——mpv 是外挂进程不经库（02 选型表行 15）。

#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::process::Stdio;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::time::Duration;

#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[allow(unused_imports)]
use tokio::process::{Child, ChildStdin, Command};
#[allow(unused_imports)]
use tokio::task::JoinHandle;

#[allow(unused_imports)]
use crate::client::{MediaClient, MediaError};

pub mod buffering;
pub mod discover;
pub mod play;
pub mod property;
pub mod screenshot;
pub mod session;
pub mod subtitle;

pub use discover::{
    find_in_path, mpv_exe_names, resolve_mpv_chain, resolve_mpv_path, MPV_ENV_VAR,
    MPV_ENV_VAR_LEGACY, MPV_QUIT_GRACE,
};
pub use play::{
    append_query_token, choose_play_url, request_play, resolve_proxy_url, PlayOptionsBody,
    PlayResponse, PlayUrl,
};
pub use session::{
    build_mpv_args, parse_av, parse_expires_at_epoch, parse_hms, play_media, resume_start_secs,
    speed_levels, watch_play_link, MpvLaunch, MpvSession, RenewOutcome, SkipOutcome,
};

// 相对跳转判据为纯函数（供 app/UI 共用一份阈值）：随 session 一同导出。
pub use session::seek_relative_target;

#[path = "player/tests.rs"]
#[cfg(test)]
mod tests;

#[path = "player/tests_contract.rs"]
#[cfg(test)]
mod tests_contract;
