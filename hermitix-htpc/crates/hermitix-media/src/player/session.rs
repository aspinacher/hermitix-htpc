// media player mpv session (rule-22 split)
#[allow(unused_imports)]
use super::discover::*;
#[allow(unused_imports)]
use super::play::*;
use super::property::*;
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

/// mpv 启动参数（Input conf 口径：旧仓 player.rs 未用 input-conf，本模块不臆造，
/// 键盘/OSD 走 mpv 默认绑定 + 05 §4.1 OSD 控件映射）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MpvLaunch {
    /// 续播起点秒（--start=；None=从头播）。
    pub start_secs: Option<f64>,
    /// 窗口标题（--force-media-title=；OSD 显示片名）。
    pub title: Option<String>,
    /// mpv profile 名（--profile=；None=不加载）。
    pub profile: Option<String>,
    /// 硬解模式（--hwdec=；None=default auto-safe）。
    pub hwdec: Option<String>,
    /// 强制窗口（--force-window；无视频轨/音频-only 源仍出窗口）。
    pub force_window: bool,
    /// 字幕轨索引（--sid=；None=默认自动）。
    pub subtitle_track: Option<i64>,
    /// 音轨索引（--aid=；None=默认自动）。
    pub audio_track: Option<i64>,
}

/// 装配 mpv 参数向量（URL 由调用方追加为末位参数）。
/// 旧仓同款：缓存/预读/硬解/网络重试四项 + 标题/续播；契约新增 force-window/
/// profile/sid/aid。
pub fn build_mpv_args(l: &MpvLaunch) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(t) = &l.title {
        a.push(format!("--force-media-title={}", t));
    }
    if l.force_window {
        a.push("--force-window".to_string());
    }
    if let Some(p) = &l.profile {
        a.push(format!("--profile={}", p));
    }
    if let Some(s) = l.start_secs.filter(|s| *s > 0.0) {
        a.push(format!("--start={}", s));
    }
    if let Some(sid) = l.subtitle_track {
        a.push(format!("--sid={}", sid));
    }
    if let Some(aid) = l.audio_track {
        a.push(format!("--aid={}", aid));
    }
    a.push(format!(
        "--hwdec={}",
        l.hwdec.as_deref().unwrap_or("auto-safe")
    ));
    // 旧仓 player.rs 同款：预缓冲 + 硬解优先 + 网络重试。
    a.push("--cache-secs=10".to_string());
    a.push("--demuxer-max-bytes=50M".to_string());
    a.push("--demuxer-readahead-secs=3".to_string());
    a.push("--network-timeout=10".to_string());
    a.push("--stream-lavf-o=reconnect_streamed=1".to_string());
    a
}

// ---------- 续播解析（旧仓算法平移：stdout 进度行 → 秒） ----------

/// 解析 mpv 状态行：`AV: 00:00:09 / 00:00:10 (99%) A-V: 0.000 Cache: 0.0s`
/// → (位置秒, 总时长秒)；非 AV 行返回 None。
pub fn parse_av(line: &str) -> Option<(f64, f64)> {
    let rest = line.trim_start().strip_prefix("AV: ")?;
    let mut it = rest.split('/');
    let cur = parse_hms(it.next()?.trim())?;
    let tot_txt = it.next()?.split_whitespace().next()?;
    let tot = parse_hms(tot_txt)?;
    Some((cur, tot))
}

/// mm:ss / hh:mm:ss / 纯秒 → f64 秒。
pub fn parse_hms(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        1 => parts[0].parse::<f64>().ok(),
        2 => Some(parts[0].parse::<f64>().ok()? * 60.0 + parts[1].parse::<f64>().ok()?),
        3 => Some(
            parts[0].parse::<f64>().ok()? * 3600.0
                + parts[1].parse::<f64>().ok()? * 60.0
                + parts[2].parse::<f64>().ok()?,
        ),
        _ => None,
    }
}

/// 解析 `PlayResponse.expires_at`（RFC3339）→ epoch 秒；缺失/解析失败 → None
/// （不过期判定保守为「不重取」，由上层联调补口径，§9-13【缺口】）。
pub fn parse_expires_at_epoch(rfc3339: Option<&str>) -> Option<i64> {
    rfc3339
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp())
}

// ---------- 外挂进程会话 ----------

/// mpv 外挂进程会话：stdout 进度行 → 续播位槽（旧仓同款，目标态 tokio 读任务）；
/// stderr 末 N 行环形缓冲仅作进程内诊断（**禁外发**：mpv 可能回显 URL，presign
/// 签名串禁入日志/上报链路）。
pub struct MpvSession {
    child: Child,
    stdin: Option<ChildStdin>,
    readers: Vec<JoinHandle<()>>,
    position: Arc<Mutex<Option<(f64, f64)>>>,
    stderr_tail: Arc<Mutex<Vec<String>>>,
    /// media_id + token + opts 供 renew 重调 play（§9-13 握手）。
    media_id: String,
    access_token: Option<String>,
    play_opts: PlayOptionsBody,
    play: PlayResponse,
    /// 暂停态（⑤步：暂停/继续命令的本端事实；mpv 未回读确认，命令即事实）。
    paused: bool,
    /// ⑳轮（Q-P21）：当前音量（0~100；mpv `set volume` 口径）。
    ///
    /// 自持语义同 `paused`（**命令即事实**：以本端最后一次成功命令为准）。
    volume: u8,
    /// ⑳轮（Q-P21）：当前静音态（mpv `set mute yes/no` 口径；自持供 M 键翻转）。
    muted: bool,
    /// ⑯轮（Q-P21-C）：当前字幕**可见性**（mpv `set sub-visibility yes/no` 口径）。
    ///
    /// 自持语义同 `muted`（**命令即事实**：成功才置态）；**回读优先**（外部 OSD 也可能改 →
    /// `subtitle_state` 回读为真相校正，回读失败才回落本值）。
    pub(crate) sub_visible: bool,
    /// ⑫轮（Q-P16）：property 回包等待槽（request_id → 数据）。
    property_slots: PropertySlots,
    /// ⑫轮：会话内 request_id 计数器（单调递增；并发读时区分回包）。
    next_request_id: i64,
    /// ㉕轮（Q-P38）：**按名 property 观察槽**（property-change 事件 → 最新值）。
    ///
    /// 与 `property_slots`（request_id 回包槽）**并存、职责不同**；读线程写、会话读
    /// （**同一 Arc**——⑫轮教训：禁各建一份 → 槽不通）。
    watch_slots: PropertyWatchSlots,
}

const STDERR_TAIL_MAX: usize = 8;

/// 相对跳转目标判据（纯函数，唯一真相）：F4 §6.2 底部栏 -10s/+10s。
///
/// - `position_secs` 未知 → None（**禁猜位置**）；
/// - 目标 = position + delta，**钳制到 [0, duration]**（duration 未知时只钳下界）；
/// - 目标 == 当前位置（delta=0 或已在边界）→ None（**禁发空转 seek**）。
///
/// 判据下沉域层（app/UI 共用一份阈值，禁两处各写）。
pub fn seek_relative_target(
    position_secs: Option<i64>,
    duration_secs: Option<i64>,
    delta_secs: i64,
) -> Option<f64> {
    let position = position_secs?;
    if position < 0 {
        return None;
    }
    let raw = position.saturating_add(delta_secs);
    let mut target = if raw < 0 { 0 } else { raw };
    if let Some(duration) = duration_secs.filter(|d| *d > 0) {
        if target > duration {
            target = duration;
        }
    }
    if target == position {
        return None;
    }
    Some(target as f64)
}

impl MpvSession {
    async fn spawn(
        mpv_path: &Path,
        url: &str,
        args: &[String],
        media_id: String,
        access_token: Option<String>,
        play_opts: PlayOptionsBody,
        play: PlayResponse,
    ) -> Result<Self, std::io::Error> {
        let mut child = Command::new(mpv_path)
            .args(args)
            .arg(url)
            // stdin 管道：优雅退出走 quit 命令（无爆音）；stdout/stderr 接空，防占满阻塞 mpv。
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut readers = Vec::new();
        let position = Arc::new(Mutex::new(None));
        // ⑫轮（Q-P16）：property 槽**读线程与会话共享同一 Arc**（禁各建一份 → 槽不通）。
        let property_slots: PropertySlots = Arc::new(Mutex::new(std::collections::HashMap::new()));
        // ㉕轮（Q-P38）：按名观察槽（property-change 事件 → 最新值；与 request_id 槽**同一生命周期**）。
        let watch_slots: PropertyWatchSlots =
            Arc::new(Mutex::new(std::collections::HashMap::new()));
        if let Some(out) = child.stdout.take() {
            let slot = Arc::clone(&position);
            // ⑫轮（Q-P16）：property 回包按 request_id 归位（读线程写槽；
            // 与会话持**同一 Arc**——禁各建一份导致槽不通）。
            let property_slots = Arc::clone(&property_slots);
            // ㉕轮（Q-P38）：读线程把 property 变化事件写入**按名槽**（与会话同一 Arc）。
            let watch_slots = Arc::clone(&watch_slots);
            readers.push(tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    // ⑫轮：先判 JSON（property 回包 / 命令响应 / 事件），
                    // 非 JSON 行（AV: 进度线）仍走 parse_av（既有位置通道不变）。
                    match parse_ipc_response(&line) {
                        IpcResponse::Property { request_id, data } => {
                            fill_slot(&property_slots, request_id, data);
                        }
                        // ㉕轮（Q-P38）：property 变化事件 → 按名槽（无 request_id，按名归位）。
                        IpcResponse::PropertyChange { name, data } => {
                            fill_watch_slot(&watch_slots, &name, data);
                        }
                        IpcResponse::NotJson => {
                            if let Some(v) = parse_av(&line) {
                                if let Ok(mut g) = slot.lock() {
                                    *g = Some(v);
                                }
                            }
                        }
                        _ => {}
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
        // stdin 在装配结构体前取出（Child 移入结构体后不可再借）。
        let mut stdin = child.stdin.take();
        // ㉕轮（Q-P38）：**订阅 property 变化事件**（mpv 默认不推 → 必须先订阅）。
        // 同步写一行命令（mpv stdin 协议：单行 JSON + 换行）；**写失败忽略**（禁因订阅失败
        // 阻断播放）——全屏态仍有轮询回读兜底（㉔轮）。
        if let Some(stream) = stdin.as_mut() {
            let command = mpv_command_json("observe_property", &["fullscreen", "1"]);
            let _ = stream
                .write_all((command.to_string() + "\n").as_bytes())
                .await;
            let _ = stream.flush().await;
        }
        Ok(MpvSession {
            child,
            stdin,
            readers,
            position,
            stderr_tail,
            media_id,
            access_token,
            play_opts,
            play,
            paused: false,
            // ⑳轮（Q-P21）：音量默认 100（满）、未静音（mpv 默认口径）。
            volume: 100,
            muted: false,
            // ⑯轮（Q-P21-C）：字幕默认可见（mpv 默认口径）。
            sub_visible: true,
            property_slots,
            // ㉕轮（Q-P38）：按名观察槽（读线程写、会话读；**同一 Arc**）。
            watch_slots,
            next_request_id: 0,
        })
    }

    // ㉕轮（Q-P38）：**订阅 property 变化事件**（mpv 默认不推 → 必须先订阅）。
    // 订阅失败**不影响会话**（禁因订阅失败阻断播放）；全屏态仍有轮询回读兜底。
    // 订阅 `fullscreen`（level 1 = 变化即推）。

    /// 最近一次解析到的 (位置秒, 总时长秒)；mpv 未打印进度行 → None。
    pub fn position(&self) -> Option<(f64, f64)> {
        self.position
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .copied()
    }

    /// ⑫轮（Q-P16）：读取 mpv property（`get_property <name>`）。
    ///
    /// 流程：分配 request_id → 登记等待槽 → 发命令（带 request_id）→ 轮询槽等回包
    /// （≤ `PROPERTY_READ_TIMEOUT_SECS`）→ 取回并清槽。
    /// - **超时即 Err**（禁无限等；超时常量 = `PROPERTY_READ_TIMEOUT_SECS`）；
    /// - 回包按 **request_id 归位**（禁按到达顺序猜）；
    /// - 失败/超时**必清槽**（禁留孤儿槽）。
    pub async fn get_property(&mut self, name: &str) -> Result<serde_json::Value, String> {
        self.next_request_id = next_request_id(self.next_request_id);
        let request_id = self.next_request_id;
        register_slot(&self.property_slots, request_id);
        let mut command = mpv_command_json("get_property", &[name]);
        if let Some(object) = command.as_object_mut() {
            object.insert(
                "request_id".to_string(),
                serde_json::Value::from(request_id),
            );
        }
        let send = self.send_command(&command).await;
        if let Err(error) = send {
            clear_slot(&self.property_slots, request_id);
            return Err(error.to_string());
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(PROPERTY_READ_TIMEOUT_SECS);
        loop {
            if let Some(data) = take_slot(&self.property_slots, request_id) {
                return Ok(data);
            }
            if std::time::Instant::now() >= deadline {
                clear_slot(&self.property_slots, request_id);
                return Err(format!(
                    "读取 mpv property {name} 超时（>{PROPERTY_READ_TIMEOUT_SECS}s）"
                ));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// ⑫轮（Q-P16）：缓冲秒数（`cache-duration` property）。
    ///
    /// - property 读失败 → None（**禁猜缓冲**）；
    /// - 值非数值/负值 → None（判据在 `property::parse_cache_seconds`）。
    pub async fn cache_duration(&mut self) -> Option<i64> {
        let data = self.get_property("cache-duration").await.ok()?;
        parse_cache_seconds(&data)
    }

    /// ㉔轮（Q-P36）：回读 mpv **全屏态**（`fullscreen` property）。
    ///
    /// - **回读 + 有限重试**：`cycle fullscreen` 的实际生效由**窗口管理层**决定（异步）→
    ///   立即回读可能仍是旧值 → 最多回读 **3 次**（间隔 100ms），取**最后一次有效值**；
    /// - 全部失败/非 bool → `None`（**未知**；**禁**回落「非全屏」= 假状态）；
    /// - **不自持态**（回读是真相源 → 自持会与 mpv 分裂）。
    pub async fn fullscreen_state(&mut self) -> Option<bool> {
        /// 回读重试次数（含首次）。
        const READ_ATTEMPTS: usize = 3;
        /// 重试间隔（毫秒）——给窗口管理层响应留时间。
        const RETRY_INTERVAL_MS: u64 = 100;
        // ㉕轮（Q-P38）：**事件优先**——按名槽有值 → 直接用（事件流无延迟、无重试）；
        // 无 → **轮询回读兜底**（保留，禁急删；覆盖「未订阅成功/旧版 mpv」）。
        if let Some(data) = watch_slot_value(&self.watch_slots, "fullscreen") {
            if let Some(value) = parse_fullscreen(&data) {
                return Some(value);
            }
        }
        let mut last = None;
        for attempt in 0..READ_ATTEMPTS {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(RETRY_INTERVAL_MS)).await;
            }
            if let Ok(data) = self.get_property("fullscreen").await {
                if let Some(value) = crate::player::property::parse_fullscreen(&data) {
                    last = Some(value);
                }
            }
        }
        last
    }

    /// ㉕轮（Q-P38）：**订阅 property 变化事件**（mpv `observe_property <name> <level>`）。
    ///
    /// mpv **默认不推** property-change → 必须**先订阅**才会推；`level` 1 = 变化即推。
    /// 订阅失败不影响会话（**禁**因订阅失败阻断播放）。
    pub async fn observe_property(&mut self, name: &str, level: u32) -> Result<(), String> {
        self.send_command(&mpv_command_json(
            "observe_property",
            &[name, &level.to_string()],
        ))
        .await
        .map_err(|error| error.to_string())
    }

    /// 进程是否仍在跑（已退出 → false；读任务收尾后 position 为最终位）。
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// stderr 末 N 行（诊断用；禁外发，presign 禁入日志）。
    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn play(&self) -> &PlayResponse {
        &self.play
    }

    /// 本次播放选中的直链是否经服务端代理（proxy?token=）。
    ///
    /// 复述 spawn 前 `choose_play_url` 的决策结果而非独立判据：token 缺失/空白时
    /// 链接走 presign 直链，此处同步报 false（与 choose_play_url 共用 `usable_token`
    /// 判据，防读写两侧分叉——见该函数注释）。
    pub fn via_proxy(&self) -> bool {
        self.access_token.as_deref().is_some_and(usable_token)
    }

    pub fn expires_at_epoch(&self) -> Option<i64> {
        parse_expires_at_epoch(self.play.expires_at.as_deref())
    }

    /// presign 到期判定（net::download::needs_renew 口径：到期前 5 分钟即重取）。
    pub fn link_needs_renew(&self, now_epoch: i64) -> bool {
        crate::downloads::link_needs_renew(self.expires_at_epoch(), now_epoch)
    }

    /// 重取 play 直链（§9-13 握手：拿新 presign/proxy_url；是否热替换播放由上层
    /// 决定——mpv 重载会断流，热替换时序属联调项【缺口】）。
    pub async fn renew_link(&mut self, client: &MediaClient) -> Result<PlayUrl, MediaError> {
        self.play = request_play(client, &self.media_id, &self.play_opts).await?;
        Ok(choose_play_url(
            &self.play,
            self.access_token.as_deref(),
            client.base_url().as_str(),
        ))
    }

    /// 退出恢复无爆音（05 §4.1 FM-MED-18）：先向 stdin 写 `quit` 让 mpv 走正常
    /// 退出路径（音频设备优雅释放/淡出）→ 等 `MPV_QUIT_GRACE` → 未退才 kill 兜底
    /// → 回收读任务（stdout EOF 后自然结束，abort 兜底）。
    /// **禁止在 Drop 里静默 kill**：Drop 不能 await，必须显式调用本方法。
    /// JSON IPC 命令写入 stdin（mpv stdin 协议：单行 JSON + 换行；通道保留供运行时控制）。
    pub async fn send_command(
        &mut self,
        command: &serde_json::Value,
    ) -> Result<(), std::io::Error> {
        if let Some(stdin) = self.stdin.as_mut() {
            let line = command.to_string() + "\n";
            stdin.write_all(line.as_bytes()).await?;
            stdin.flush().await?;
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "mpv stdin 已关闭（会话已 stop）",
            ))
        }
    }

    /// FM-MED-28：倍速切换（0.5~2.0x；T3 正例切换 ≤1s、反例进度按真实时长）。
    pub async fn set_speed(&mut self, speed: f64) -> Result<(), String> {
        validate_speed(speed)?;
        self.send_command(&mpv_command_json("set", &["speed", &format!("{speed}")]))
            .await
            .map_err(|e| e.to_string())
    }

    /// FM-MED-14：音轨/字幕切换（--aid/--sid 运行时版；None=默认自动）。
    pub async fn set_tracks(&mut self, aid: Option<i64>, sid: Option<i64>) -> Result<(), String> {
        validate_track_index(aid)?;
        validate_track_index(sid)?;
        if let Some(a) = aid {
            self.send_command(&mpv_command_json("set", &["aid", &a.to_string()]))
                .await
                .map_err(|e| e.to_string())?;
        }
        if let Some(s) = sid {
            self.send_command(&mpv_command_json("set", &["sid", &s.to_string()]))
                .await
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// 暂停/继续（⑤步 · F4 底部控制栏「播放暂停」）：沿用域内 **JSON IPC**
    /// （与 set_speed/set_tracks 同通道，禁另立 IPC 形态；音乐域的文本 IPC 是各域自范式，
    /// 禁跨域混用）。
    ///
    /// 语义：暂停=mpv `set pause yes`，**不断流、保进度**（同音乐域口径）；
    /// 写 stdin 失败 → `Err`（**禁假暂停**：失败必须让上层知道）。
    pub async fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        let flag = if paused { "yes" } else { "no" };
        self.send_command(&mpv_command_json("set", &["pause", flag]))
            .await
            .map_err(|error| error.to_string())?;
        self.paused = paused;
        Ok(())
    }

    /// ⑳轮（Q-P21）：设置音量（0~100；mpv `set volume N`）。
    ///
    /// 写 stdin 失败 → `Err`（**禁假音量**）；**成功才置自持态**（禁状态分裂）。
    pub async fn set_volume(&mut self, volume: u8) -> Result<(), String> {
        self.send_command(&mpv_command_json("set", &["volume", &volume.to_string()]))
            .await
            .map_err(|error| error.to_string())?;
        self.volume = volume;
        Ok(())
    }

    /// ⑳轮（Q-P21）：音量步进（`delta` 正=增、负=减；**夹 0~100**）。
    ///
    /// 步长取 **5%**（Q-P34：实现细节，可调）。返回**生效后的音量**。
    pub async fn adjust_volume(&mut self, delta: i32) -> Result<u8, String> {
        let target = volume_after_delta(self.volume as i32, delta);
        self.set_volume(target).await?;
        Ok(target)
    }

    /// ⑳轮（Q-P21）：设置静音态（mpv `set mute yes/no`）；**成功才置自持态**。
    pub async fn set_muted(&mut self, muted: bool) -> Result<(), String> {
        let flag = if muted { "yes" } else { "no" };
        self.send_command(&mpv_command_json("set", &["mute", flag]))
            .await
            .map_err(|error| error.to_string())?;
        self.muted = muted;
        Ok(())
    }

    /// ⑳轮（Q-P21）：翻转静音态（mpv `set mute` 是**设值**语义 → 需当前态才能翻转）。
    ///
    /// 返回**生效后的静音态**。
    pub async fn toggle_muted(&mut self) -> Result<bool, String> {
        let next = !self.muted;
        self.set_muted(next).await?;
        Ok(next)
    }

    /// ⑳轮（Q-P21）：切换全屏（mpv `cycle fullscreen`——**自带切换语义**）。
    ///
    /// **不自持全屏态**（cycle 即事实；禁造多余状态）。
    pub async fn toggle_fullscreen(&mut self) -> Result<(), String> {
        self.send_command(&mpv_command_json("cycle", &["fullscreen"]))
            .await
            .map_err(|error| error.to_string())
    }

    /// ⑳轮（Q-P21）：当前音量（0~100；回显用）。
    pub fn volume(&self) -> u8 {
        self.volume
    }

    /// ⑳轮（Q-P21）：当前静音态（回显用）。
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// 会话内暂停态（供 app 层判心跳跳过与事件回写）。
    ///
    /// 注：mpv 未回读确认，置位以**本端最后一次命令**为准（与音乐域同口径：命令即事实）。
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// 相对跳转（-10s/+10s；F4 §6.2 底部栏）：位置未知 → Ok(None)（不动作）；
    /// 否则按判据算目标 → seek_to → 回目标秒（供 UI 回显）。
    pub async fn seek_relative(&mut self, delta_secs: i64) -> Result<Option<f64>, String> {
        let (position, duration) = match self.position() {
            Some((position, duration)) => (Some(position as i64), Some(duration as i64)),
            None => (None, None),
        };
        let Some(target) = crate::player::seek_relative_target(position, duration, delta_secs)
        else {
            return Ok(None);
        };
        self.seek_to(target).await?;
        Ok(Some(target))
    }

    /// auto_skip（③步 · FM-MED-25）：按当前位置 + 本地 marks 判据决定是否跳过片头。
    ///
    /// 判据复用 `db::marks::auto_skip_target`（唯一真相，禁复刻阈值）：
    /// - 位置未知（mpv 未打出 AV: 进度行）→ `SkipOutcome::None`（不动作，禁臆造位置）；
    /// - 命中片头（position < intro）→ `seek_to(intro)` → `Skipped{secs}`；
    /// - 命中片尾（position ≥ outro）→ **仅提示不强跳** → `OutroHint{secs}`；
    /// - `already_handled=true` → `None`（幂等防重由上层持有，marks.rs 注释明写）。
    ///
    /// 失败语义：seek 写 stdin 失败 → `Err`（**禁静默**：跳不过要让上层知道）。
    pub async fn auto_skip(
        &mut self,
        mark: &crate::db::marks::MediaMark,
        already_handled: bool,
    ) -> Result<SkipOutcome, String> {
        let Some((position, _duration)) = self.position() else {
            return Ok(SkipOutcome::None);
        };
        match crate::db::marks::auto_skip_target(position as i64, mark, already_handled) {
            Some(crate::db::marks::SkipAction::SeekTo(secs)) => {
                self.seek_to(secs as f64).await?;
                Ok(SkipOutcome::Skipped { secs })
            }
            Some(crate::db::marks::SkipAction::ShowOutroHint) => Ok(SkipOutcome::OutroHint {
                secs: mark.outro_secs.unwrap_or_default(),
            }),
            None => Ok(SkipOutcome::None),
        }
    }

    /// 到期重取 + 换链（看门狗的**单次动作**语义，2026-12-09 ②步）。
    ///
    /// 判据唯一：`link_needs_renew`（到期前 5 分钟，downloads.rs:27-31），不复刻。
    /// - 未到期 → `RenewOutcome::NotDue`（**零网络请求**，禁空转）；
    /// - 到期 → `renew_link` 重取新链；`replace=true` 时用 mpv 标准 JSON IPC
    ///   `loadfile <url> replace` **真换链**（播放不中断、进度延续）；
    ///   `replace=false` 时仅刷新句柄内 play（上层须知未换链）。
    ///
    /// 失败语义：换链写 stdin 失败 → `Err`（**禁静默**：换链失败必须让上层知道）。
    pub async fn renew_if_needed(
        &mut self,
        client: &MediaClient,
        now_epoch: i64,
        replace: bool,
    ) -> Result<RenewOutcome, MediaError> {
        if !self.link_needs_renew(now_epoch) {
            return Ok(RenewOutcome::NotDue);
        }
        let url = self.renew_link(client).await?;
        if !replace {
            return Ok(RenewOutcome::Renewed);
        }
        self.send_command(&mpv_command_json("loadfile", &[&url.url, "replace"]))
            .await
            .map_err(|error| MediaError::External {
                service: "mpv".into(),
                message: format!("换链失败（mpv loadfile replace）：{error}"),
            })?;
        Ok(RenewOutcome::Replaced)
    }

    /// FM-MED-25：章节/区间跳过（seek 绝对秒；降级链上层按 skip 点调用）。
    pub async fn seek_to(&mut self, secs: f64) -> Result<(), String> {
        if secs < 0.0 {
            return Err(format!("seek 秒数非负要求：{secs}"));
        }
        self.send_command(&mpv_command_json("seek", &[&format!("{secs}"), "absolute"]))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn stop(&mut self) {
        // quit 走 send_command（通道保留语义统一）；EOF 兜底保留（stdin 写失败=进程已退）。
        if self
            .send_command(&mpv_command_json("quit", &[]))
            .await
            .is_err()
        {
            let _ = self.child.kill().await;
        }
        match tokio::time::timeout(MPV_QUIT_GRACE, self.child.wait()).await {
            Ok(_) => {}
            Err(_) => {
                let _ = self.child.kill().await;
                let _ = self.child.wait().await; // 收尸防 zombie
            }
        }
        for r in self.readers.drain(..) {
            r.abort();
        }
    }
}

/// FM-MED-28 校验：倍速范围 0.5~2.0（T3 正例区间；出界拒绝由调用方落日志）。
pub(crate) fn validate_speed(speed: f64) -> Result<(), String> {
    if (0.5..=2.0).contains(&speed) {
        Ok(())
    } else {
        Err(format!("倍速出界（0.5~2.0）：{speed}"))
    }
}

/// ⑳轮（Q-P21）：音量步进后的目标值（**纯函数**，夹 0~100）。
///
/// 步长取 5（Q-P34：实现细节，可调）。`current` 越界 → 先夹到 0~100 再步进
/// （禁把非法当前值带进结果）。
pub fn volume_after_delta(current: i32, delta: i32) -> u8 {
    /// 音量步长（百分比）。
    const VOLUME_STEP: i32 = 5;
    let base = current.clamp(0, 100);
    (base + delta * VOLUME_STEP).clamp(0, 100) as u8
}

/// FM-MED-14 校验：轨索引非负（None=默认自动）。
pub(crate) fn validate_track_index(idx: Option<i64>) -> Result<(), String> {
    match idx {
        None => Ok(()),
        Some(n) if n >= 0 => Ok(()),
        Some(n) => Err(format!("轨索引非负要求：{n}")),
    }
}

/// mpv IPC 响应/事件分类（纯函数）：单行 stdout JSON → 结构化结果。
#[derive(Debug, Clone, PartialEq)]
pub enum IpcResponse {
    /// 命令成功（{"error":"success"}）。
    Success,
    /// 命令失败（{"error":"<消息>"}）。
    Error(String),
    /// 事件行（{"event":"<名>"}，如 seek/file-loaded/end-file）。
    Event(String),
    /// ㉕轮（Q-P38）：**property 变化事件**（`{"event":"property-change","name":<名>,"data":<值>}`）。
    ///
    /// 需**先 `observe_property` 订阅**（mpv 默认不推）；**无 request_id** → 按名归位
    /// （与 property **回包**形态不同：回包有**顶层** `request_id`+`data`）。
    PropertyChange {
        name: String,
        data: serde_json::Value,
    },
    /// **property 回包**（{"data":<值>,"request_id":N}）——⑫轮新增（Q-P16）。
    /// 回包按 `request_id` 归位到对应等待方（禁按到达顺序猜）。
    Property {
        request_id: i64,
        data: serde_json::Value,
    },
    /// 非 JSON 行（terminal 文本混流，如 AV: 进度行）。
    NotJson,
}

/// MED-28/14 响应处理前置：stdout 单行分类（纯函数；路由由 IPC 读线程做）。
///
/// ⑫轮（Q-P16）：新增 **property 回包**形态 —— mpv 的 `get_property` 回包为
/// `{"data":<值>,"request_id":N}`（无 `error`/`event` 键）→ 旧口径落 `NotJson` 被丢弃。
pub fn parse_ipc_response(line: &str) -> IpcResponse {
    let v: serde_json::Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => return IpcResponse::NotJson,
    };
    if let Some(ev) = v.get("event").and_then(|e| e.as_str()) {
        // ㉕轮（Q-P38）：property 变化事件**细分**（事件名 = property-change 且带 name）；
        // 其它事件仍是 `Event(name)`（**不改**既有语义）。
        if ev == "property-change" {
            if let (Some(name), Some(data)) =
                (v.get("name").and_then(|n| n.as_str()), v.get("data"))
            {
                return IpcResponse::PropertyChange {
                    name: name.to_string(),
                    data: data.clone(),
                };
            }
        }
        return IpcResponse::Event(ev.to_string());
    }
    // ⑫轮：property 回包（带 request_id **且有 data 键**）——须在 error 分支**之前**判
    // （property 读取失败时回包可能同时带 error 字段）。
    //
    // 判据必须**同时**看 request_id 与 data：mpv 的**命令响应也带 request_id**
    // （如 `{"error":"success","request_id":1}`）→ 只看 request_id 会把命令响应误判为 property。
    if let (Some(request_id), Some(data)) = (
        v.get("request_id").and_then(|id| id.as_i64()),
        v.get("data"),
    ) {
        return IpcResponse::Property {
            request_id,
            data: data.clone(),
        };
    }
    match v.get("error").and_then(|e| e.as_str()) {
        Some("success") => IpcResponse::Success,
        Some(msg) => IpcResponse::Error(msg.to_string()),
        None => IpcResponse::NotJson,
    }
}

/// ⑫轮：property 读取等待槽与 request_id 分配迁至 `player/property.rs`
/// （rule-22 按主题拆分；本文件只留会话侧接线）。
/// mpv JSON IPC 命令构造（纯函数可测）：{"command": [name, ...args]}。
pub(crate) fn mpv_command_json(name: &str, args: &[&str]) -> serde_json::Value {
    let mut cmd = vec![serde_json::Value::String(name.to_string())];
    for a in args {
        cmd.push(serde_json::Value::String((*a).to_string()));
    }
    serde_json::json!({ "command": cmd })
}
/// 倍速档位集合（唯一真相；F4 规定区间 0.5~2.0x，未给档位集合）。
/// 档位取区间端点 + 常用档（1.25/1.5），域层 `validate_speed` 仍是唯一合法性判据。
pub fn speed_levels() -> &'static [f64] {
    &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0]
}

/// auto_skip 结果（③步：播放位置 → 跳过动作的终态）。
#[derive(Debug, Clone, PartialEq)]
pub enum SkipOutcome {
    /// 无标记 / 未命中 / 无位置 → 不动作。
    None,
    /// 已跳到片头出点（秒）。
    Skipped { secs: i64 },
    /// 进入片尾区间 → **仅提示不强跳**（域层 MED-25 语义：outro=提示不强跳）。
    OutroHint { secs: i64 },
}

/// 续期结果（renew_if_needed 的终态；上层据此决定是否需要介入）。
#[derive(Debug, Clone, PartialEq)]
pub enum RenewOutcome {
    /// 未到期（零网络请求；禁空转）。
    NotDue,
    /// 已重取新链但**未换链**（replace=false：仅刷新句柄内 play，
    /// 正在播的 mpv 仍持旧链——上层须知其语义）。
    Renewed,
    /// 已重取新链并**换链成功**（mpv loadfile replace，播放不中断）。
    Replaced,
}

/// 续播起点判据（纯函数）：本地 last_position（秒）+ duration → 起播秒。
///
/// 口径（FM-MED-04 续播 + 04 §4.1 MEDIA-26）：
/// - `last_position <= 0` → None（从头播）；
/// - `last_position >= duration * 90%` → None（**已看透从头播**，禁从结尾起播）；
/// - 其余 → Some(last_position)。
///
/// 边界（已知限制，Q-P5）：服务端真相=meta.playback_progress，本函数用本地
/// media_items.last_position（客户端冗余列）——服务端**无单条目续播查询端点**，
/// 故多设备取较新者（误差 <5s）当前不可保证。
pub fn resume_start_secs(last_position: i64, duration: Option<i64>) -> Option<f64> {
    if last_position <= 0 {
        return None;
    }
    if let Some(d) = duration {
        if d > 0 && last_position.saturating_mul(10) >= d.saturating_mul(9) {
            return None;
        }
    }
    Some(last_position as f64)
}

/// presign 到期重取看门狗（MEDIA-26/D-MEDIA-03 §9-13【缺口】联调项）：
/// 每 `interval` 检查 `needs_renew`（`now` 参数化可测），命中即重调 play 并把
/// 新直链交给 `on_renew`（热替换/重启策略由上层定）。循环不自退——上层 spawn
/// 后按 `is_running()` 或 abort 终止。
pub async fn watch_play_link<N, F>(
    session: &mut MpvSession,
    client: &MediaClient,
    interval: Duration,
    now: N,
    mut on_renew: F,
) -> Result<(), MediaError>
where
    N: Fn() -> i64,
    F: FnMut(&PlayUrl),
{
    loop {
        tokio::time::sleep(interval).await;
        if !session.link_needs_renew(now()) {
            continue;
        }
        let url = session.renew_link(client).await?;
        on_renew(&url);
    }
}

/// 完整播放链路（MED-26）：request_play → 选直链（proxy?token= 优行）→
/// resolve mpv 候选链 → MpvLaunch 装配 → spawn → 读任务接进度。
/// `mpv_path` 显式指定（测试/自定义优先）；None=走候选链解析。
pub async fn play_media(
    client: &MediaClient,
    media_id: &str,
    launch: &MpvLaunch,
    opts: &PlayOptionsBody,
    mpv_path: Option<&Path>,
    access_token: Option<String>,
) -> Result<MpvSession, MediaError> {
    let play = request_play(client, media_id, opts).await?;
    let selected = choose_play_url(&play, access_token.as_deref(), client.base_url().as_str());
    let path = match mpv_path {
        Some(p) => p.to_path_buf(),
        None => resolve_mpv_path().ok_or_else(|| MediaError::External {
            service: "mpv".into(),
            message: "未找到 mpv 可执行（HERMITIX_MPV / 常见安装目录 / PATH 均未命中）".into(),
        })?,
    };
    let args = build_mpv_args(launch);
    MpvSession::spawn(
        &path,
        &selected.url,
        &args,
        media_id.to_string(),
        access_token,
        opts.clone(),
        play,
    )
    .await
    .map_err(|e| MediaError::External {
        service: "mpv".into(),
        message: format!("启动 mpv 进程失败: {e}"),
    })
}
