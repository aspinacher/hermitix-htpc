//! 媒体键钩子（批次 RT-6；D-RT-03 遗留项落地）。
//!
//! 口径来源：05 §368「翻页三方式 = 点屏幕左右边缘 / 方向键 / 音量键（BOO-13，
//! 三种均一次操作生效）」+ 同节 BOO-14「媒体键映射上一段/下一段」；书籍域
//! `05 §493` 快捷键表「空格/←→/方向键/音量键/T/N/B」。
//!
//! # 方案选型（窗子类化 vs 全局 LL 键钩）
//!
//! - **窗子类化（SetWindowLongPtrW GWLP_WNDPROC 拦截 WM_APPCOMMAND）**：只在本窗
//!   收到消息（前台）时触发、无全局捕获；但取 GDK 窗口 HWND 需 `gdk4-win32` crate
//!   入册（域 registry 白名单外，且「目的可达、替身存在」不满足 07 §7 三步走
//!   无替身 prong——全局钩用已入册的 `windows` crate 即可实现同一能力），否。
//! - **全局 WH_KEYBOARD_LL 钩（选定）**：零新 crate；仅**阅读器沉浸窗可见期**安装
//!   （connect_map 起钩、connect_unmap 停钩），窗隐藏即交还系统默认行为，无全局
//!   常驻捕获；命中键吞掉（返回非零，抑制系统音量 OSD），未命中 CallNextHookEx
//!   原样放行。
//! - 硬件边界：标准键盘/USB 键盘的音量与媒体键以 VK + 扫描码双通路到达 LL 钩
//!   （AutoHotkey `Volume_*`/`Media_*` 同款机制先例）；部分非标准 HID 遥控器的
//!   消费页用法在内核即被丢弃（kbdhid.sys 无扫描码/VK 可映射），任何用户态方案
//!   均收不到——属硬件依赖，非本设计缺陷，登记交接文档。
//!
//! # 分层
//!
//! - **纯映射层（跨平台可测）**：`MediaKeyAction` + `key_event_action`（VK 主匹、
//!   vk=0 时扫描码回退、LLKHF_UP/LLKHF_INJECTED 过滤）+ `is_key_down`（仅
//!   WM_KEYDOWN/WM_SYSKEYDOWN）。零平台依赖，单测矩阵覆盖。
//! - **Windows 实现层**：`MediaKeySession`（守卫：专用消息泵线程 + LL 钩；Drop
//!   停钩 join）+ `attach`（connect_map/unmap 生命周期 + async_channel bounded(1)
//!   回合主循环；钩内只 try_send 禁阻塞——D-C-13 同款教训）。
//! - **非 Windows**：`attach` 空实现（编译净、零行为）；音量键翻页为 Windows
//!   输入面语义，其余平台由边缘点击/键盘两面覆盖（05 §368 的桌面落点即 Windows）。
//!
//! # 分发语义（ReaderPage::handle_media_key）
//!
//! 音量上/下 → `turn(PageTurn::Next/Prev)`（与方向键同路：边界沉默 + 翻页即
//! 重置跟读会话禁跨页续播）；媒体下一段/上一段 → `TtsNext/TtsPrev`（域层 D3
//! 门控：Idle no-op，禁媒体键绕过 T 键起播跳首段）；媒体停止 → `TtsStop`；
//! 播放/暂停 → `submit_tts_toggle()`（Speaking↔Paused 切换，Idle/Finished 起播
//! 本页）。音量静音**不映射**（非 05 §368/§493 指定键，保持系统默认）。

// ====== 纯映射层（跨平台） ======

/// 媒体键动作（UI 分发语义；app 桥协议归 ReaderRequest）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKeyAction {
    /// 音量上 → 翻下页（05 §368 三输入之三）。
    PageNext,
    /// 音量下 → 翻上页。
    PagePrev,
    /// 媒体播放/暂停 → 跟读起播/暂停/恢复切换（同 T 键）。
    TtsToggle,
    /// 媒体停止 → 停止跟读。
    TtsStop,
    /// 媒体下一段。
    TtsNext,
    /// 媒体上一段。
    TtsPrev,
}

// —— Win32 虚拟键码（VK；多媒体键位固定值，跨 Windows 版本稳定）——
const VK_VOLUME_MUTE: u32 = 0x20;
const VK_VOLUME_DOWN: u32 = 0x2E;
const VK_VOLUME_UP: u32 = 0x30;
const VK_MEDIA_NEXT_TRACK: u32 = 0xB0;
const VK_MEDIA_PREV_TRACK: u32 = 0xB1;
const VK_MEDIA_STOP: u32 = 0xB2;
const VK_MEDIA_PLAY_PAUSE: u32 = 0xB3;

// —— 扫描码回退（vk=0 路径；Consumer Control 用法，AHK SC 表同值）——
const SC_VOLUME_UP: u32 = 0x30;
const SC_VOLUME_DOWN: u32 = 0x2E;
const SC_VOLUME_MUTE: u32 = 0x20;
const SC_MEDIA_NEXT_TRACK: u32 = 0x19;
const SC_MEDIA_PREV_TRACK: u32 = 0x10;
const SC_MEDIA_STOP: u32 = 0x24;
const SC_MEDIA_PLAY_PAUSE: u32 = 0x22;

// —— KBDLLHOOKSTRUCT.flags 位（LL hook 送达本进程线程的上下文）——
// （LLKHF_EXTENDED=0x01 显式不参与过滤——扩展键标志不影响匹配；仅测试矩阵引用。）
const LLKHF_INJECTED: u32 = 0x10;
const LLKHF_UP: u32 = 0x80;

/// 窗口消息：WM_KEYDOWN / WM_SYSKEYDOWN（只在这两个消息上触发动作，忽略松开与其余）。
const WM_KEYDOWN: u32 = 0x0100;
const WM_SYSKEYDOWN: u32 = 0x0104;

/// 键消息是否键位按下（WM_KEYDOWN/WM_SYSKEYDOWN；钩子 wParam 用）。
pub fn is_key_down(message: u32) -> bool {
    message == WM_KEYDOWN || message == WM_SYSKEYDOWN
}

/// 虚拟键码 → 动作（vk 主通路；静音与未知键 None=不映射）。
pub fn vk_action(vk: u32) -> Option<MediaKeyAction> {
    match vk {
        VK_VOLUME_UP => Some(MediaKeyAction::PageNext),
        VK_VOLUME_DOWN => Some(MediaKeyAction::PagePrev),
        VK_MEDIA_NEXT_TRACK => Some(MediaKeyAction::TtsNext),
        VK_MEDIA_PREV_TRACK => Some(MediaKeyAction::TtsPrev),
        VK_MEDIA_STOP => Some(MediaKeyAction::TtsStop),
        VK_MEDIA_PLAY_PAUSE => Some(MediaKeyAction::TtsToggle),
        // 音量静音：05 §368/§493 未指定为阅读输入面，保持系统默认（不吞键）。
        VK_VOLUME_MUTE => None,
        _ => None,
    }
}

/// 扫描码 → 动作（vk=0 的回退通路；口径同 `vk_action`）。
pub fn scan_action(scan: u32) -> Option<MediaKeyAction> {
    match scan {
        SC_VOLUME_UP => Some(MediaKeyAction::PageNext),
        SC_VOLUME_DOWN => Some(MediaKeyAction::PagePrev),
        SC_MEDIA_NEXT_TRACK => Some(MediaKeyAction::TtsNext),
        SC_MEDIA_PREV_TRACK => Some(MediaKeyAction::TtsPrev),
        SC_MEDIA_STOP => Some(MediaKeyAction::TtsStop),
        SC_MEDIA_PLAY_PAUSE => Some(MediaKeyAction::TtsToggle),
        SC_VOLUME_MUTE => None,
        _ => None,
    }
}

/// LL 钩键事件 → 动作（纯函数；钩子 proc 与单测同入口）。
///
/// - 仅键位按下（`LLKHF_UP` 置位的松开事件忽略）；
/// - `LLKHF_INJECTED`（SendInput 注入）忽略——本应用不注入键，防自激回环；
/// - vk 主匹配；vk=0（部分消费页通路只报扫描码）按扫描码回退；
/// - 返回 `Some` = 命中阅读输入面（钩子吞键 + 分发）；`None` = 放行系统默认。
pub fn key_event_action(vk: u32, scan: u32, flags: u32) -> Option<MediaKeyAction> {
    if flags & (LLKHF_UP | LLKHF_INJECTED) != 0 {
        return None;
    }
    vk_action(vk).or_else(|| if vk == 0 { scan_action(scan) } else { None })
}

// ====== Windows 实现层（窗可见期安装；非 Windows 空实现） ======

#[cfg(windows)]
mod win {
    use super::{is_key_down, key_event_action, MediaKeyAction};
    use gtk4::prelude::WidgetExt;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
        KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_QUIT,
    };

    /// 会话共享态（钩子 proc 经 thread_local 取用；只在安装线程上下文运行）。
    struct SessionShared {
        tx: async_channel::Sender<MediaKeyAction>,
    }

    thread_local! {
        static CTX: RefCell<Option<Arc<SessionShared>>> = const { RefCell::new(None) };
    }

    /// LL 键盘钩 proc（extern "system"；运行于安装线程上下文 → thread_local 安全）。
    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == 0 && is_key_down(wparam.0 as u32) {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if let Some(action) = key_event_action(info.vkCode, info.scanCode, info.flags.0) {
                let delivered = CTX.with(|ctx| {
                    ctx.borrow()
                        .as_ref()
                        .map(|shared| shared.tx.try_send(action).is_ok())
                        .unwrap_or(false)
                });
                if delivered {
                    // 命中阅读输入面：吞键（抑制系统音量 OSD），不再走默认处理。
                    return LRESULT(1);
                }
                // 通道满（主循环未及时排空）：放行一次默认行为——吞键不可靠时
                // 宁可让系统音量变化，也不静默丢用户输入（D-C-13 教训的钩子侧版）。
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    /// 媒体键会话（守卫）：专用消息泵线程 + LL 钩；Drop 停钩并 join。
    pub struct MediaKeySession {
        thread_id: Arc<AtomicU32>,
        thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    }

    impl MediaKeySession {
        /// 起会话（消息泵线程装钩；装钩失败线程自行退出，句柄为 None）。
        ///
        /// 登记握手（D-UI-01）：线程先存 tid 再经 `ready` 通道回传，本函数
        /// 返回前必读完登记信号——杜绝「connect_unmap 的 Drop 早于线程注册」
        /// 窗口（旧实现 tid 恒可能读 0：Drop 跳过 WM_QUIT 后 join 挂死在
        /// GetMessageW 消息泵上）。spawn 成功后闭包无提前返回路径，recv 必
        /// 完成；发送端丢弃=线程已崩，此时 join 同样立即返回，不引入新挂死面。
        pub fn start(tx: async_channel::Sender<MediaKeyAction>) -> Option<Self> {
            let thread_id = Arc::new(AtomicU32::new(0));
            let tid_for_thread = thread_id.clone();
            let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<()>(1);
            let handle = std::thread::Builder::new()
                .name("hermitix-media-keys".to_string())
                .spawn(move || {
                    let tid = tid_for_thread;
                    // 先登记上下文与线程 id：主线程 Drop 时据此发 WM_QUIT。
                    let shared = Arc::new(SessionShared { tx });
                    CTX.with(|ctx| *ctx.borrow_mut() = Some(shared));
                    let current = unsafe { GetCurrentThreadId() };
                    tid.store(current, Ordering::SeqCst);
                    let _ = ready_tx.send(());
                    let hook = match unsafe {
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), HINSTANCE::default(), 0)
                    } {
                        Ok(hook) => hook,
                        Err(_) => {
                            // 装钩失败：清上下文退出（会话退化=无媒体键，边缘/键盘两输入面仍在）。
                            CTX.with(|ctx| *ctx.borrow_mut() = None);
                            return;
                        }
                    };
                    let mut msg = MSG::default();
                    unsafe {
                        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                            let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                            windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
                        }
                        let _ = UnhookWindowsHookEx(hook);
                    }
                    CTX.with(|ctx| *ctx.borrow_mut() = None);
                })
                .ok()?;
            // 登记握手：收到完成信号才返回（tid 必已非 0，Drop 的 WM_QUIT 通路必达）。
            let _ = ready_rx.recv();
            Some(Self {
                thread_id,
                thread: Mutex::new(Some(handle)),
            })
        }

        /// 已登记的钩子线程 id（仅回归断言用；0=未登记）。
        #[cfg(test)]
        pub(crate) fn thread_id(&self) -> u32 {
            self.thread_id.load(Ordering::SeqCst)
        }
    }

    impl Drop for MediaKeySession {
        fn drop(&mut self) {
            // tid 非 0 由 start 登记握手保证（D-UI-01）；此处的 0 兜底仅防
            // 「发送端已崩、join 立即返回」的病态路径，不再承载竞态语义。
            let tid = self.thread_id.load(Ordering::SeqCst);
            if tid != 0 {
                // WM_QUIT 破消息泵；线程退出前卸钩。
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            if let Some(handle) = self.thread.lock().unwrap().take() {
                let _ = handle.join();
            }
        }
    }

    /// 安装媒体键接线：阅读器窗可见期装钩、隐藏期卸钩；分发回合主循环。
    ///
    /// - `connect_map`/`connect_unmap` 配对：全屏沉浸窗 present 即 map、收起即 unmap；
    /// - 回合通道 `async_channel bounded(1)` + `glib::spawn_future_local` 常驻 drain
    ///   （与 session 生命周期解耦：session 随窗可见性起停，drain 随壳层存续）；
    /// - 钩内只 `try_send`（禁阻塞：D-C-13 同款教训）。
    pub fn attach(page: &crate::reader::ReaderPage, window: &gtk4::ApplicationWindow) {
        let (tx, rx) = async_channel::bounded::<MediaKeyAction>(1);
        let page_for_drain = page.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(action) = rx.recv().await {
                page_for_drain.handle_media_key(action);
            }
        });
        let session: Rc<RefCell<Option<MediaKeySession>>> = Rc::new(RefCell::new(None));
        let session_in = session.clone();
        let tx_in = tx.clone();
        window.connect_map(move |_| {
            if session_in.borrow().is_none() {
                *session_in.borrow_mut() = MediaKeySession::start(tx_in.clone());
            }
        });
        let session_out = session;
        window.connect_unmap(move |_| {
            *session_out.borrow_mut() = None;
        });
    }
}

#[cfg(windows)]
pub use win::attach;

/// 非 Windows 平台：媒体键为 Windows 输入面语义（音量键/媒体键），空实现编译净。
#[cfg(not(windows))]
pub fn attach(_page: &crate::reader::ReaderPage, _window: &gtk4::ApplicationWindow) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// 扩展键标志位（仅测试矩阵引用：断言不影响匹配）。
    const LLKHF_EXTENDED: u32 = 0x01;

    #[test]
    fn volume_keys_page_turn() {
        assert_eq!(vk_action(VK_VOLUME_UP), Some(MediaKeyAction::PageNext));
        assert_eq!(vk_action(VK_VOLUME_DOWN), Some(MediaKeyAction::PagePrev));
    }

    #[test]
    fn media_keys_tts_mapping() {
        assert_eq!(
            vk_action(VK_MEDIA_NEXT_TRACK),
            Some(MediaKeyAction::TtsNext)
        );
        assert_eq!(
            vk_action(VK_MEDIA_PREV_TRACK),
            Some(MediaKeyAction::TtsPrev)
        );
        assert_eq!(vk_action(VK_MEDIA_STOP), Some(MediaKeyAction::TtsStop));
        assert_eq!(
            vk_action(VK_MEDIA_PLAY_PAUSE),
            Some(MediaKeyAction::TtsToggle)
        );
    }

    #[test]
    fn mute_and_unknown_pass_through() {
        assert_eq!(vk_action(VK_VOLUME_MUTE), None, "静音不映射（系统默认）");
        assert_eq!(vk_action(0x41), None, "A 键不映射");
        assert_eq!(scan_action(0x1E), None, "未知扫描码不映射");
    }

    /// D-UI-01 回归：`start` 返回时线程 id 必已登记——旧实现无握手，
    /// connect_unmap 的 Drop 可早于注册（tid=0 → 跳过 WM_QUIT → join
    /// 挂死在消息泵）。真起真停两态（交互桌面装钩成功走完整生命周期；
    /// 无桌面会话装钩失败走线程自退）都须立即干净返回。
    #[cfg(windows)]
    #[test]
    fn media_key_session_registers_before_return() {
        use super::win::MediaKeySession;
        let (tx, _rx) = async_channel::bounded::<MediaKeyAction>(1);
        let session = MediaKeySession::start(tx).expect("会话应可启动（装钩成败均返回 Some）");
        assert!(
            session.thread_id() != 0,
            "start 返回前线程 id 必须已登记（否则 Drop 无法发 WM_QUIT）"
        );
        drop(session);
    }

    #[test]
    fn scan_fallback_when_vk_zero() {
        // 消费页通路 vk=0 只报扫描码（AHK SC 表同值）。
        assert_eq!(
            key_event_action(0, SC_VOLUME_UP, 0),
            Some(MediaKeyAction::PageNext)
        );
        assert_eq!(
            key_event_action(0, SC_VOLUME_DOWN, 0),
            Some(MediaKeyAction::PagePrev)
        );
        assert_eq!(
            key_event_action(0, SC_MEDIA_PLAY_PAUSE, 0),
            Some(MediaKeyAction::TtsToggle)
        );
        assert_eq!(
            key_event_action(0, SC_MEDIA_NEXT_TRACK, 0),
            Some(MediaKeyAction::TtsNext)
        );
        assert_eq!(
            key_event_action(0, SC_MEDIA_PREV_TRACK, 0),
            Some(MediaKeyAction::TtsPrev)
        );
        assert_eq!(
            key_event_action(0, SC_MEDIA_STOP, 0),
            Some(MediaKeyAction::TtsStop)
        );
    }

    #[test]
    fn scan_fallback_only_when_vk_zero() {
        // vk 非零时扫描码不参与匹配（防键位错配：如普通键盘 vk=0x41 'A' 与
        // SC_VOLUME_UP=0x30 同值场景，须以 vk 为准不误触发翻页）。
        assert_eq!(key_event_action(0x41 /* 'A' */, SC_VOLUME_UP, 0), None);
    }

    #[test]
    fn release_and_injected_events_ignored() {
        let up = LLKHF_UP;
        let injected = LLKHF_INJECTED;
        assert_eq!(key_event_action(VK_VOLUME_UP, 0, up), None, "松开事件忽略");
        assert_eq!(
            key_event_action(VK_VOLUME_UP, 0, injected),
            None,
            "注入事件忽略（防自激回环）"
        );
        assert_eq!(
            key_event_action(VK_VOLUME_UP, 0, LLKHF_EXTENDED),
            Some(MediaKeyAction::PageNext),
            "扩展键标志不影响匹配"
        );
    }

    #[test]
    fn key_down_messages_only() {
        assert!(is_key_down(WM_KEYDOWN));
        assert!(is_key_down(WM_SYSKEYDOWN));
        assert!(!is_key_down(0x0101), "WM_KEYUP 不触发");
        assert!(!is_key_down(0x0000), "WM_NULL 不触发");
    }
}
