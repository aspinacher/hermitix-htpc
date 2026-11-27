//! 播放器：以独立进程方式调用 mpv 播放预签名直链 / 服务端 Range 代理地址。
//!
//! 选用进程方式（而非 libmpv 链接）的原因：无需在开发机上安装 libmpv 开发库，
//! 只要用户机器装有 mpv 播放器即可工作。mpv 原生支持 HTTP Range，
//! 通过下列参数实现秒开与缓冲控制。

use std::process::{Child, Command, Stdio};
use std::io::BufRead;
use std::sync::{Arc, Mutex};

/// 解析 mpv 可执行文件路径。
///
/// 优先顺序：`HERMIT_MPV` 环境变量 → 常见安装位置 → PATH 中的 `mpv`。
///
/// 之所以要探测安装位置：winget 安装的 mpv（`shinchiro.mpv`）落在
/// `C:\Program Files\MPV Player\mpv.exe`，**不会写入 PATH**，只按 PATH 查找会误报
/// “未安装”（2026-11-17 在本机实测发现）。
pub fn resolve_mpv_path() -> String {
    if let Ok(p) = std::env::var("HERMIT_MPV") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    for c in mpv_candidates() {
        if std::path::Path::new(&c).is_file() {
            return c;
        }
    }
    // 都没找到：仍返回 mpv，交由系统按 PATH 查找（保持原有的明确报错）
    "mpv".to_string()
}

/// 常见 Windows 安装位置（按优先级）
fn mpv_candidates() -> Vec<String> {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
    let pf86 =
        std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let home = std::env::var("USERPROFILE").unwrap_or_default();

    let mut v = vec![
        // winget: shinchiro.mpv
        format!(r"{}\MPV Player\mpv.exe", pf),
        format!(r"{}\mpv\mpv.exe", pf),
        format!(r"{}\mpv\mpv.exe", pf86),
    ];
    if !local.is_empty() {
        v.push(format!(r"{}\Programs\mpv\mpv.exe", local));
        v.push(format!(r"{}\Microsoft\WinGet\Links\mpv.exe", local));
    }
    if !home.is_empty() {
        v.push(format!(r"{}\scoop\apps\mpv\current\mpv.exe", home));
    }
    v
}

pub struct Player {
    child: Option<Child>,
    mpv_path: String,
    /// 从 mpv 状态行解析出的最新进度（秒）
    position: Arc<Mutex<Option<(f64, f64)>>>,
    /// 读 stdout 的后台线程；stop() 里 join，保证读完最后一行
    reader: Option<std::thread::JoinHandle<()>>,
}

impl Player {
    pub fn new() -> Self {
        Self {
            child: None,
            mpv_path: resolve_mpv_path(),
            position: Arc::new(Mutex::new(None)),
            reader: None,
        }
    }

    #[allow(dead_code)] // 预留：自定义 mpv 路径
    pub fn with_mpv_path(mut self, path: &str) -> Self {
        self.mpv_path = path.to_string();
        self
    }

    /// 播放一个 URL（预签名直链或服务端 /stream 地址）
    pub fn play(&mut self, url: &str, auth: Option<&str>, start_pos: Option<f64>, title: &str) -> std::io::Result<()> {
        self.play_inner(url, auth, start_pos, title)
    }

    /// 兼容入口：无鉴权头直链播放
    pub fn play_direct(&mut self, url: &str) -> std::io::Result<()> {
        self.play_inner(url, None, None, "Hermit Media")
    }

    fn play_inner(&mut self, url: &str, auth: Option<&str>, start_pos: Option<f64>, title: &str) -> std::io::Result<()> {
        self.stop();
        *self.position.lock().unwrap() = None;
        let mut child = Command::new(&self.mpv_path)
            // 窗口/OSD 标题显示正在观看的片名（vision「窗口标题显示当前照片」对齐）
            .arg(format!("--force-media-title={}", title))
            // 预缓冲：首 3 秒数据达到即开播，之后维持 10 秒缓冲
            .arg("--cache-secs=10")
            .arg("--demuxer-max-bytes=50M")
            .arg("--demuxer-readahead-secs=3")
            // 硬解优先
            .arg("--hwdec=auto-safe")
            // 网络重试与超时
            .arg("--network-timeout=10")
            .arg("--stream-lavf-o=reconnect_streamed=1")
            // 捕获 stdout：mpv 的进度行 AV: mm:ss / mm:ss 走这里。
            // 由后台线程持续读出并解析 -- 既拿得到播放位置（用于续播上报），
            // 也避免管道缓冲占满后反过来阻塞 mpv。
            .stdout(Stdio::piped())
            .args(start_pos.iter().map(|p| format!("--start={}", p)))
            .args(auth.iter().map(|a| format!("--http-header-fields=Authorization: {}", a)))
            .arg(url)
            .spawn()?;

        if let Some(out) = child.stdout.take() {
            let slot = self.position.clone();
            let reader = std::thread::spawn(move || {
                for line in std::io::BufReader::new(out).lines().flatten() {
                    if let Some(v) = parse_av(&line) {
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(v);
                        }
                    }
                }
            });
            self.reader = Some(reader);
        }
        self.child = Some(child);
        Ok(())
    }

/// 最近一次解析到的播放进度：(位置秒, 总时长秒)。

    /// mpv 尚未打印进度行（刚起播或源无法解码）时返回 None。
    pub fn position(&self) -> Option<(f64, f64)> {
        *self.position.lock().unwrap()
    }
    /// 记录播放进度（由外部定时调用，参考 媒体文档/架构设计 播放流程）
    pub fn is_running(&mut self) -> bool {
        match self.child.as_mut() {
            Some(c) => c.try_wait().map(|s| s.is_none()).unwrap_or(false),
            None => false,
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        // 先等 mpv 退出（stdout 到 EOF），再等读线程把最后一行消费完，
        // 这样 stop() 之后 position() 一定能读到最终位置。
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 解析 mpv 状态行，取回播放位置与总时长（秒）。

/// mpv 默认向 stdout 打印进度行，形如：
/// AV: 00:00:09 / 00:00:10 (99%) A-V: 0.000 Cache: 0.0s
/// 只取前两段时间，忽略其余字段；解析不到返回 None。
pub fn parse_av(line: &str) -> Option<(f64, f64)> {
    let rest = line.trim_start_matches("AV: ");
    if rest.len() == line.trim().len() {
        return None;
    }
    let mut it = rest.split('/');
    let cur = parse_hms(it.next()?.trim())?;
    let tot_txt = it.next()?.trim().split_whitespace().next()?;
    let tot = parse_hms(tot_txt)?;
    Some((cur, tot))
}

/// 解析 mm:ss 或 hh:mm:ss 为秒
pub fn parse_hms(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        1 => parts[0].parse::<f64>().ok(),
        2 => Some(parts[0].parse::<f64>().ok()? * 60.0 + parts[1].parse::<f64>().ok()?),
        3 => Some(parts[0].parse::<f64>().ok()? * 3600.0
                + parts[1].parse::<f64>().ok()? * 60.0
                + parts[2].parse::<f64>().ok()?),
        _ => None,
    }
}
