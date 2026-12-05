//! M6-e 音乐播放后端（app 层；B1 纪律落点：hermitix-music 禁引音频依赖，真实现归外壳）。
//!
//! 方案 A（派工要点裁决建议）：mpv 外挂进程——与 hermitix-media player 同范式
//!（stdin quit 优雅退出无爆音、stdout AV: 进度行解析、stderr 末 N 行环诊禁外发）；
//! 复用 media 的 `parse_av`/`resolve_mpv_path` 两个公开纯函数（唯一真相，禁第二套）。
//!
//! 边界（诚实口径）：
//! - **mpv 不可用=显式降级**：`mpv_available()` 为 false 时 UI 播放钮恒 disabled，
//!   禁无声空转（禁假播放红线）；
//! - 设备枚举=mpv `--audio-device=help` 探针（解析失败回落 default 单项）；
//! - 切设备=下次 play 起效（重建会话时带 `--audio-device`；v1 不做热切换，
//!   SC-09 三秒内同进度续播由「quit+重播+--start=续点」路径保证）；
//! - MUS-16 位完美/独占态：仅 AudioExclusiveGuard 插桩（归 app/guard 层），本后端不持会话。

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};

use hermitix_music::client::MusicError;
use hermitix_music::player::AudioOutput;

/// stderr 诊断环上限（与 media player 同值；presign 签名串禁入日志/上报）。
const STDERR_TAIL_MAX: usize = 8;

/// mpv 是否可用（exe 解析 + 版本探针一次）。
pub fn mpv_available() -> bool {
    resolve_mpv().is_some()
}

/// mpv 可执行解析（复用 media 唯一真相；禁在 app 层复刻候选链）。
fn resolve_mpv() -> Option<PathBuf> {
    hermitix_media::player::resolve_mpv_path()
}

// ---------- 设备枚举（纯解析 + 探针） ----------

/// 解析 `mpv --audio-device=help` 输出行 → 设备 id/name 列表。
///
/// mpv 输出形态（实证口径）：每行一个设备，`auto` 为首项；行首两个空格缩进，
/// 形如 `  wasapi ({默认})` 或 `  openal`。解析失败/空=回落 default 单项，
/// **不编造设备**。
pub fn parse_audio_device_help(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('-')
            || trimmed.ends_with(':')
            || trimmed.starts_with("Available")
        {
            continue;
        }
        // 设备行 = 无空格分隔的描述头；取首段作 id，整行作 name。
        let id = trimmed
            .split_whitespace()
            .next()
            .unwrap_or(trimmed)
            .to_string();
        if id == "auto" || !id.is_empty() {
            out.push((id, trimmed.to_string()));
        }
    }
    if out.is_empty() {
        out.push(("default".to_string(), "默认输出设备".to_string()));
    }
    out
}

/// 同步设备探针（构造期调用；std Command 一次性 output，失败=default 单项）。
fn probe_audio_devices_blocking() -> Vec<(String, String)> {
    let Some(mpv) = resolve_mpv() else {
        return parse_audio_device_help("");
    };
    let Ok(out) = std::process::Command::new(mpv)
        .arg("--audio-device=help")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
    else {
        return parse_audio_device_help("");
    };
    let text = if out.stderr.is_empty() {
        String::from_utf8_lossy(&out.stdout).to_string()
    } else {
        String::from_utf8_lossy(&out.stderr).to_string()
    };
    parse_audio_device_help(&text)
}
// ---------- 外挂进程会话（media player 同范式） ----------

/// mpv 音乐播放会话：stdout 进度行 → 位置槽；stdin quit 优雅退出。
pub struct MpvMusicSession {
    child: Child,
    stdin: Option<ChildStdin>,
    readers: Vec<tokio::task::JoinHandle<()>>,
    position: Arc<Mutex<Option<(f64, f64)>>>,
    stderr_tail: Arc<Mutex<Vec<String>>>,
}

impl MpvMusicSession {
    /// 起播（url=presign 直链或本地缓存文件；start=续播秒；device=目标设备 id）。
    pub async fn spawn(
        url: &str,
        start_secs: Option<f64>,
        device_id: Option<&str>,
    ) -> Result<Self, std::io::Error> {
        let mpv = resolve_mpv()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "mpv 可执行未找到"))?;
        let mut cmd = Command::new(mpv);
        cmd.arg("--idle=no")
            .arg("--no-video") // 纯音频：不开视频窗口/解码链
            .arg("--force-window=no");
        if let Some(device) = device_id.filter(|d| *d != "default") {
            cmd.arg(format!("--audio-device={device}"));
        }
        if let Some(start) = start_secs.filter(|s| *s > 0.0) {
            cmd.arg(format!("--start={start}"));
        }
        let mut child = cmd
            .arg(url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let position: Arc<Mutex<Option<(f64, f64)>>> = Arc::new(Mutex::new(None));
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            let slot = Arc::clone(&position);
            readers.push(tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Some(v) = hermitix_media::player::parse_av(&line) {
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(v);
                        }
                    }
                }
            }));
        }
        let stderr_tail: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        if let Some(err) = child.stderr.take() {
            let slot = Arc::clone(&stderr_tail);
            readers.push(tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(mut g) = slot.lock() {
                        if g.len() >= STDERR_TAIL_MAX {
                            g.remove(0);
                        }
                        g.push(line);
                    }
                }
            }));
        }
        let stdin = child.stdin.take();
        Ok(Self {
            child,
            stdin,
            readers,
            position,
            stderr_tail,
        })
    }

    /// 最近 (位置秒, 总时长秒)；mpv 未打进度行 → None。
    pub fn position(&self) -> Option<(f64, f64)> {
        self.position
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .copied()
    }

    /// 进程是否在跑。
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// stderr 末 N 行（诊断；禁外发）。
    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 暂停/继续（stdin set pause yes/no；不断流、保进度）。
    pub async fn set_paused(&mut self, paused: bool) {
        if let Some(stdin) = self.stdin.as_mut() {
            let cmd = if paused {
                "set pause yes\n"
            } else {
                "set pause no\n"
            };
            let _ = stdin.write_all(cmd.as_bytes()).await;
            let _ = stdin.flush().await;
        }
    }

    /// 优雅退出（stdin quit；音频设备正常释放=无爆音，05 §4.1）。
    pub fn quit(&mut self) {
        if let Some(stdin) = self.stdin.as_mut() {
            let _ = stdin.write_all(b"quit\n");
            let _ = stdin.flush();
        }
    }
}

impl Drop for MpvMusicSession {
    fn drop(&mut self) {
        self.quit();
        // 宽限后强杀（禁孤儿进程红线；media player 收编先例）。
        for _ in 0..20 {
            if !self.is_running() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = self.child.kill();
    }
}

// ---------- AudioOutput 实现（域 trait 的 app 层落地） ----------

/// mpv 音频输出后端：设备枚举 + 选择（选择作用于下次起播）。
pub struct MpvAudioOutput {
    devices: Vec<(String, String)>,
    selected: Option<String>,
}

impl MpvAudioOutput {
    /// 构造（探针一次；mpv 缺失=空清单=调用方应走降级态）。
    pub fn new() -> Self {
        Self {
            devices: probe_audio_devices_blocking(),
            selected: None,
        }
    }

    /// 已选设备 id（None=default）。
    pub fn selected_device(&self) -> Option<&str> {
        self.selected.as_deref()
    }
}

impl Default for MpvAudioOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioOutput for MpvAudioOutput {
    fn output_devices(&self) -> Vec<hermitix_music::player::AudioDevice> {
        self.devices
            .iter()
            .map(|(id, name)| hermitix_music::player::AudioDevice {
                id: id.clone(),
                name: name.clone(),
                is_default: self.selected.as_deref() == Some(id.as_str())
                    || (self.selected.is_none() && id == "default"),
            })
            .collect()
    }

    fn select_output_device(&mut self, device_id: &str) -> Result<(), MusicError> {
        if !self.devices.iter().any(|(id, _)| id == device_id) {
            return Err(MusicError::Validation(format!(
                "未知输出设备：{device_id}（可用设备见 output_devices）"
            )));
        }
        self.selected = Some(device_id.to_string());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_help_parses_indented_lines_and_falls_back() {
        let text = "Available audio outputs:\n  auto (自动选择)\n  wasapi\n  openal\n";
        let devices = parse_audio_device_help(text);
        assert_eq!(devices[0].0, "auto");
        assert!(devices.iter().any(|(id, _)| id == "wasapi"));
        assert!(devices.iter().any(|(id, _)| id == "openal"));
        // 空/不可解析=回落 default 单项，不编造。
        let fallback = parse_audio_device_help("");
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].0, "default");
    }

    #[test]
    fn mpv_availability_probe_is_total() {
        // 无论本机有无 mpv 都不得 panic；有则 true 无则 false。
        let _ = mpv_available();
    }

    #[test]
    fn select_unknown_device_is_validation() {
        let mut output = MpvAudioOutput {
            devices: vec![("default".to_string(), "默认输出设备".to_string())],
            selected: None,
        };
        assert!(output.select_output_device("nope").is_err());
        assert!(output.select_output_device("default").is_ok());
        assert_eq!(output.selected_device(), Some("default"));
    }

    #[test]
    fn device_list_default_flag_follows_selection() {
        let mut output = MpvAudioOutput {
            devices: vec![("default".to_string(), "默认输出设备".to_string())],
            selected: None,
        };
        let devices = output.output_devices();
        assert!(devices[0].is_default, "未选时 default 置默认位");
        output.selected = Some("default".to_string());
        assert!(output.output_devices()[0].is_default);
    }
}
