//! 三语言字符串表（简中/繁中/英文）。语言偏好存 cache.db 的 "lang"。
//! tr(key) 按当前语言返回文本；未命中回退简中。

use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang { ZhCn, ZhTw, En }

impl Lang {
    pub fn from_str(s: &str) -> Lang {
        match s {
            "zh-TW" => Lang::ZhTw,
            "en" => Lang::En,
            _ => Lang::ZhCn,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self { Lang::ZhCn => "zh-CN", Lang::ZhTw => "zh-TW", Lang::En => "en" }
    }
    pub fn label(&self) -> &'static str {
        match self { Lang::ZhCn => "简体中文", Lang::ZhTw => "繁體中文", Lang::En => "English" }
    }
    pub fn next(&self) -> Lang {
        match self { Lang::ZhCn => Lang::ZhTw, Lang::ZhTw => Lang::En, Lang::En => Lang::ZhCn }
    }
}

static LANG: RwLock<Lang> = RwLock::new(Lang::ZhCn);

pub fn set_lang(l: Lang) { *LANG.write().unwrap() = l; }
pub fn current() -> Lang { *LANG.read().unwrap() }

/// 取文本：k = (简中, 繁中, 英文)
pub fn tr(k: &str) -> String {
    let lang = current();
    TABLE.get().and_then(|m| m.get(k)).map(|(zh, tw, en)| {
        (match lang { Lang::ZhCn => zh, Lang::ZhTw => tw, Lang::En => en }).to_string()
    }).unwrap_or_else(|| k.to_string())
}

/// 带参数格式化（{} 占位）
pub fn trf(k: &str, args: &[&str]) -> String {
    let mut s = tr(k);
    for a in args {
        s = s.replacen("{}", a, 1);
    }
    s
}

static TABLE: std::sync::OnceLock<HashMap<&'static str, (&'static str, &'static str, &'static str)>> = std::sync::OnceLock::new();

pub fn init_table() {
    let m: HashMap<&'static str, (&'static str, &'static str, &'static str)> = [
        ("app_tagline", ("家庭媒体中心 · 桌面端", "家庭媒體中心 · 桌面端", "Home media center · desktop")),
        ("feat_domains", ("影片 / 音乐 / 图片 / 图书 / 文档 五域一体", "影片 / 音樂 / 圖片 / 圖書 / 文檔 五域一體", "Video / music / photos / books / docs in one")),
        ("feat_lan", ("本地局域网直连，数据完全自持", "本地區域網路直連，數據完全自持", "LAN direct, data stays yours")),
        ("feat_chain", ("上传 · 转码 · 播放 全链路桌面体验", "上傳 · 轉碼 · 播放 全鏈路桌面體驗", "Upload · transcode · playback full chain")),
        ("form_title", ("登录你的媒体库", "登錄你的媒體庫", "Sign in to your library")),
        ("server_addr", ("服务端地址", "伺服器位址", "Server address")),
        ("username", ("用户名", "使用者名稱", "Username")),
        ("password", ("密码", "密碼", "Password")),
        ("login_btn", ("登 录", "登 錄", "Sign in")),
        ("pair_link", ("使用扫码配对登录", "使用掃碼配對登錄", "Sign in with pairing code")),
        ("upload_btn", ("上传视频…", "上傳影片…", "Upload video…")),
        ("refresh_btn", ("刷新列表", "重新整理列表", "Refresh")),
        ("play_btn", ("播放选中", "播放選中", "Play selected")),
        ("transcode_btn", ("转码选中 (720p)", "轉碼選中 (720p)", "Transcode selected (720p)")),
        ("account", ("账号", "帳號", "Account")),
        ("lang_menu", ("语言", "語言", "Language")),
        ("theme_menu", ("皮肤", "外觀", "Theme")),
        ("logout", ("登出", "登出", "Sign out")),
        ("lang_switched", ("已切换语言", "已切換語言", "Language switched")),
        ("theme_switched", ("已切换皮肤", "已切換外觀", "Theme switched")),
        ("logged_out", ("已登出", "已登出", "Signed out")),
        ("login_expired", ("登录已过期，请重新登录", "登錄已過期，請重新登錄", "Session expired, please sign in again")),
        ("auto_logged_in", ("已自动登录（使用记住的凭据）", "已自動登錄（使用記住的憑據）", "Auto signed in with saved credentials")),
        ("not_connected", ("未连接", "未連線", "Not connected")),
        ("refreshing", ("正在刷新列表…", "正在重新整理列表…", "Refreshing list…")),
        ("list_refreshed", ("列表已刷新，共 {} 条", "列表已刷新，共 {} 條", "List refreshed, {} items")),
        ("uploading", ("正在上传 {}/{}：{} …", "正在上傳 {}/{}：{} …", "Uploading {}/{}: {} …")),
        ("upload_done", ("上传完成 {}/{} 个文件", "上傳完成 {}/{} 個檔案", "Upload finished {}/{} files")),
        ("upload_failed", ("上传失败：{}：{}", "上傳失敗：{}：{}", "Upload failed: {}: {}")),
        ("pick_video", ("请选择要上传的视频文件…", "請選擇要上傳的影片檔案…", "Pick video files to upload…")),
        ("login_expired_relogin", ("登录已过期，请重新登录", "登錄已過期，請重新登錄", "Session expired, please sign in again")),
        ("no_match", ("无匹配「{}」的媒体", "無匹配「{}」的媒體", "No media matching \"{}\"")),
        ("theme_dark", ("暗色", "暗色", "Dark")),
        ("theme_light", ("亮色", "亮色", "Light")),
        ("theme_ocean", ("海雾", "海霧", "Ocean")),
        ("search_hint", ("搜索媒体…", "搜尋媒體…", "Search media…")),
        ("fullscreen_hint", ("F 全屏 / Esc 退出 / F5 刷新", "F 全螢幕 / Esc 退出 / F5 重新整理", "F fullscreen / Esc exit / F5 refresh")),
        // —— 分类树右键菜单（新建/新建子/删除分类 + 名称输入弹层）——
        ("ctx_new_cat", ("新建分类", "新增分類", "New category")),
        ("ctx_new_subcat", ("新建子分类", "新增子分類", "New subcategory")),
        ("ctx_del_cat", ("删除分类", "刪除分類", "Delete category")),
        ("ctx_rename", ("重命名", "重命名", "Rename")),
        ("cat_save", ("保存", "儲存", "Save")),
        ("rename_done", ("分类已重命名：{}", "分類已重命名：{}", "Category renamed: {}")),
        ("rename_failed", ("重命名失败：{}", "重命名失敗：{}", "Failed to rename category: {}")),
        // —— R4 全量接线（gui.rs 剩余硬编码串，U1 收口）——
        ("pair_backup_btn", ("扫码配对(备用)", "掃碼配對(備用)", "Scan-pair (backup)")),
        ("tip_refresh", ("重新拉取媒体列表（F5）", "重新拉取媒體列表（F5）", "Reload media list (F5)")),
        ("qr_placeholder", ("扫码登录：连接后这里会显示二维码，用手机 App 扫码绑定", "掃碼登入：連線後這裡會顯示二維碼，用手機 App 掃碼綁定", "Pairing: QR code appears here after connecting; scan it with the mobile app")),
        ("hint_main", ("提示：双击条目直接播放（外部 mpv），或选中后提交转码（720p）。", "提示：雙擊條目直接播放（外部 mpv），或選中後提交轉碼（720p）。", "Tip: double-click an item to play it (external mpv), or select it and transcode (720p).")),
        ("tip_play", ("用 mpv 播放选中的视频；有转码产物时自动播 720p 流", "用 mpv 播放選中的影片；有轉碼產物時自動播 720p 流", "Play selected video with mpv; auto-plays 720p stream when available")),
        ("tip_transcode", ("提交 hls_720 转码任务：服务端 ffmpeg 自动转码，完成后播放走低码率流", "提交 hls_720 轉碼任務：伺服器 ffmpeg 自動轉碼，完成後播放走低碼率流", "Submit hls_720 transcode: server-side ffmpeg; playback uses low-bitrate stream when done")),
        ("resume_base", ("▶ 继续上次观看", "▶ 繼續上次觀看", "▶ Resume playback")),
        ("resume_fmt", ("▶ 继续：{}", "▶ 繼續：{}", "▶ Resume: {}")),
        ("del_sel_btn", ("删除选中", "刪除選中", "Delete selected")),
        ("tip_del", ("删除选中条目：源文件与转码产物一并清理，不可恢复", "刪除選中條目：原始檔與轉碼產物一併清理，不可復原", "Delete selected item: source file and transcode outputs are removed; irreversible")),
        ("tip_upload", ("选择一个或多个视频上传到服务端（自动登记媒体库并触发转码）", "選擇一個或多個影片上傳到伺服器（自動登記媒體庫並觸發轉碼）", "Pick one or more videos to upload (auto-registers library and triggers transcode)")),
        ("qr_done", ("扫码登录已完成", "掃碼登入已完成", "QR sign-in completed")),
        ("all_categories", ("全部分类", "全部分類", "All categories")),
        ("empty_category", ("该分类下暂无媒体：先对媒体库执行扫描，或换个分类", "該分類下暫無媒體：先對媒體庫執行掃描，或換個分類", "No media in this category: run a library scan or pick another")),
        ("refreshing_by_cat", ("正在按分类刷新列表…", "正在按分類重新整理列表…", "Refreshing by category…")),
        ("need_connect", ("请先连接服务端", "請先連線伺服器", "Connect to the server first")),
        ("select_first", ("请先在列表中选择一个条目", "請先在列表中選擇一個條目", "Select an item in the list first")),
        ("fetching_url", ("正在获取播放地址…", "正在取得播放位址…", "Fetching playback URL…")),
        ("no_history", ("暂无播放记录", "暫無播放記錄", "No playback history yet")),
        ("deleting", ("正在删除…", "正在刪除…", "Deleting…")),
        ("deleted", ("已删除", "已刪除", "Deleted")),
        ("del_media_confirm", ("确认删除该条目？\n源文件与转码产物将一并清理，不可恢复。", "確認刪除該條目？\n原始檔與轉碼產物將一併清理，不可復原。", "Delete this item?\nSource file and transcode outputs will be removed; irreversible.")),
        ("delete_failed", ("删除失败：{}", "刪除失敗：{}", "Delete failed: {}")),
        ("transcode_busy", ("已有转码任务进行中，请稍候", "已有轉碼任務進行中，請稍候", "A transcode task is already running; wait a moment")),
        ("transcode_submitting", ("正在提交转码任务…", "正在提交轉碼任務…", "Submitting transcode task…")),
        ("fill_server_login", ("请填写服务端地址，例如 http://127.0.0.1:18080", "請填寫伺服器位址，例如 http://127.0.0.1:18080", "Enter the server address, e.g. http://127.0.0.1:18080")),
        ("fill_user_pass", ("请填写用户名与密码", "請填寫使用者名稱與密碼", "Enter username and password")),
        ("logging_in", ("正在登录…", "正在登入…", "Signing in…")),
        ("login_ok", ("登录成功，正在拉取媒体列表…", "登入成功，正在拉取媒體列表…", "Signed in; loading media list…")),
        ("login_failed", ("登录失败：{}", "登入失敗：{}", "Sign-in failed: {}")),
        ("fill_server_pair", ("请先填写服务端地址，例如 http://192.168.1.10:8080", "請先填寫伺服器位址，例如 http://192.168.1.10:8080", "Enter the server address first, e.g. http://192.168.1.10:8080")),
        ("connecting_wait", ("正在连接并等待扫码…", "正在連線並等待掃碼…", "Connecting and waiting for scan…")),
        ("fill_server_short", ("请先填写服务端地址", "請先填寫伺服器位址", "Enter the server address first")),
        ("pairing_started", ("已发起扫码配对，请在下方二维码就绪后用手机 App 扫码", "已發起掃碼配對，請在下方二維碼就緒後用手機 App 掃碼", "Pairing started; scan the QR code below with the mobile app")),
        ("login_required_server", ("请先登录服务端", "請先登入伺服器", "Sign in to the server first")),
        ("login_required_upload", ("尚未登录，无法上传", "尚未登入，無法上傳", "Not signed in; upload unavailable")),
        ("upload_dlg_title", ("选择要上传的视频", "選擇要上傳的影片", "Choose videos to upload")),
        ("upload_filter_name", ("视频文件 (mp4/mkv/avi/mov/webm)", "影片檔案 (mp4/mkv/avi/mov/webm)", "Video files (mp4/mkv/avi/mov/webm)")),
        ("no_file_selected", ("未选择文件", "未選擇檔案", "No file selected")),
        ("read_file_failed", ("读取文件失败：{}", "讀取檔案失敗：{}", "Failed to read file: {}")),
        ("no_match_searching", ("搜索中：「{}」的媒体", "搜尋中：「{}」的媒體", "Searching media matching \"{}\"")),
        ("runtime_failed", ("创建运行时失败：{}", "建立執行時失敗：{}", "Failed to create runtime: {}")),
        ("connecting_fmt", ("正在连接 {} …", "正在連線 {} …", "Connecting to {} …")),
        ("connect_failed", ("连接失败：{}", "連線失敗：{}", "Connect failed: {}")),
        ("connected_fmt", ("已连接：{}", "已連線：{}", "Connected: {}")),
        ("pair_start_failed", ("发起配对失败：{}", "發起配對失敗：{}", "Failed to start pairing: {}")),
        ("scan_hint", ("请用手机 App 扫描左侧二维码绑定（60 秒内有效）", "請用手機 App 掃描左側二維碼綁定（60 秒內有效）", "Scan the QR code with the mobile app to bind (valid 60s)")),
        ("poll_pair_failed", ("轮询配对状态失败：{}", "輪詢配對狀態失敗：{}", "Failed to poll pairing status: {}")),
        ("pair_expired", ("配对已过期，请重新连接", "配對已過期，請重新連線", "Pairing expired; reconnect")),
        ("fetch_media_failed", ("拉取媒体列表失败：{}", "拉取媒體列表失敗：{}", "Failed to fetch media list: {}")),
        ("media_count", ("媒体库共 {} 个条目", "媒體庫共 {} 個條目", "Library has {} items")),
        ("refresh_failed", ("刷新列表失败：{}", "重新整理列表失敗：{}", "Failed to refresh list: {}")),
        ("transcode_submit_failed", ("提交转码失败：{}（确认服务端已配置 ffmpeg）", "提交轉碼失敗：{}（確認伺服器已設定 ffmpeg）", "Transcode submit failed: {} (check server ffmpeg config)")),
        ("transcode_submitted", ("转码任务已提交：{}", "轉碼任務已提交：{}", "Transcode task submitted: {}")),
        ("transcode_poll_failed", ("查询转码状态失败：{}", "查詢轉碼狀態失敗：{}", "Failed to query transcode status: {}")),
        ("transcode_done", ("转码完成：{}", "轉碼完成：{}", "Transcode finished: {}")),
        ("transcode_failed", ("转码失败：{}", "轉碼失敗：{}", "Transcode failed: {}")),
        ("unknown_reason", ("未知原因", "未知原因", "unknown reason")),
        ("transcoding_pct", ("转码中… {}%", "轉碼中… {}%", "Transcoding… {}%")),
        ("transcode_timeout", ("转码超时（超过 5 分钟），请稍后手动刷新查看", "轉碼逾時（超過 5 分鐘），請稍後手動重新整理查看", "Transcode timed out (>5 min); refresh manually later")),
        ("play_url_failed", ("获取播放地址失败：{}", "取得播放位址失敗：{}", "Failed to get playback URL: {}")),
        ("failed_prefix", ("失败：{}", "失敗：{}", "Failed: {}")),
        ("playing_fmt", ("正在用 mpv 播放：{}", "正在用 mpv 播放：{}", "Playing with mpv: {}")),
        ("playback_ended", ("播放结束", "播放結束", "Playback finished")),
        // —— R15 扫描入库 ——
        ("scan_btn", ("扫描入库", "掃描入庫", "Scan libraries")),
        ("tip_scan", ("扫描各媒体库目录，把新文件登记进列表", "掃描各媒體庫目錄，把新檔案登記進列表", "Scan library folders to register new files")),
        ("scan_busy", ("扫描已在进行中，请稍候", "掃描已在進行中，請稍候", "A scan is already running; wait a moment")),
        ("scan_running_fmt", ("正在扫描 {} …", "正在掃描 {} …", "Scanning {} …")),
        ("scan_lib_failed", ("扫描 {} 失败：{}", "掃描 {} 失敗：{}", "Scan {} failed: {}")),
        ("scan_done_fmt", ("扫描完成：新增 {} / 刷新 {} / 跳过 {}", "掃描完成：新增 {} / 重新整理 {} / 跳過 {}", "Scan finished: {} added / {} refreshed / {} skipped")),
        ("no_libraries", ("未配置媒体库，请先在服务端添加", "未配置媒體庫，請先在伺服器新增", "No libraries configured; add one on the server first")),
        ("fetch_libs_failed", ("获取媒体库列表失败：{}", "取得媒體庫列表失敗：{}", "Failed to fetch libraries: {}")),
        // —— R16 关闭守卫 ——
        ("close_playing_confirm", ("正在播放中。关闭窗口将停止播放，确定退出？", "正在播放中。關閉視窗將停止播放，確定退出？", "Playback is running. Closing the window will stop it. Quit anyway?")),
        ("dlg_quit", ("退出", "退出", "Quit")),
        // —— R27 自动发现（mDNS）——
        ("discover_btn", ("自动发现", "自動發現", "Auto-discover")),
        ("tip_discover", ("搜索局域网内正在运行的 Hermit 服务端", "搜尋區域網路內正在執行的 Hermit 伺服器", "Search the LAN for a running Hermit server")),
        ("discovering", ("正在搜索局域网内的服务端…", "正在搜尋區域網路內的伺服器…", "Searching the LAN for the server…")),
        ("discovered_fmt", ("已发现服务端：{}", "已發現伺服器：{}", "Server found: {}")),
        ("discover_none", ("未发现（服务端需与客户端同网段）；可手动填写地址", "未發現（伺服器需與用戶端同網段）；可手動填寫位址", "Not found (server must be on the same network); enter the address manually")),
        ("mpv_failed", ("启动 mpv 失败：{}（请确认已安装 mpv 并加入 PATH）", "啟動 mpv 失敗：{}（請確認已安裝 mpv 並加入 PATH）", "Failed to launch mpv: {} (make sure mpv is installed and in PATH)")),
        // —— R6 媒体行右键：移动到分类 ——
        ("ctx_move_to", ("移动到分类", "移動到分類", "Move to category")),
        ("ctx_move_out", ("移出分类", "移出分類", "Remove from category")),
        ("moving", ("正在移动…", "正在移動…", "Moving…")),
        ("moved_fmt", ("已移动到分类「{}」", "已移動到分類「{}」", "Moved to category \"{}\"")),
        ("moved_out", ("已移出分类", "已移出分類", "Removed from category")),
        ("move_failed", ("移动失败：{}", "移動失敗：{}", "Move failed: {}")),
        ("upload_assign_failed", ("文件已上传，但归入分类失败：{}", "檔案已上傳，但歸入分類失敗：{}", "Uploaded, but failed to assign category: {}")),
        ("del_cat_confirm", ("确定删除分类「{}」？", "確定刪除分類「{}」？", "Delete category \"{}\"?")),
        ("del_cat_confirm_items", ("确定删除「{}」？该分类下有 {} 条媒体，删除后将变为未分类。", "確定刪除「{}」？該分類下有 {} 條媒體，刪除後將變為未分類。", "Delete \"{}\"? It holds {} items, which will become uncategorized.")),
        ("del_cat_has_child", ("该分类含子分类，请先删除子分类", "該分類含子分類，請先刪除子分類", "Category has subcategories; delete them first")),
        ("del_cat_doing", ("正在删除分类…", "正在刪除分類…", "Deleting category…")),
        ("del_cat_done", ("分类已删除：{}", "分類已刪除：{}", "Category deleted: {}")),
        ("del_cat_failed", ("删除分类失败：{}", "刪除分類失敗：{}", "Failed to delete category: {}")),
        ("dlg_cancel", ("取消", "取消", "Cancel")),
        ("dlg_delete", ("删除", "刪除", "Delete")),
        ("cat_name_ph", ("输入分类名称", "輸入分類名稱", "Enter category name")),
        ("cat_submit", ("创建", "建立", "Create")),
        ("cat_name_required", ("请输入分类名称", "請輸入分類名稱", "Please enter a category name")),
        ("cat_need_login", ("尚未连接服务端，登录后再试", "尚未連線伺服器，登入後再試", "Not connected; sign in first")),
        ("cat_created", ("分类已创建：{}", "分類已建立：{}", "Category created: {}")),
        ("cat_create_failed", ("创建分类失败：{}", "建立分類失敗：{}", "Failed to create category: {}")),
        ("cat_fetch_failed", ("拉取分类失败：{}", "拉取分類失敗：{}", "Failed to fetch categories: {}"))
    ].into_iter().collect();
    TABLE.set(m).ok();
}
