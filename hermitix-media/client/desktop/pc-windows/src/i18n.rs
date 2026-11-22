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
        ("lang_switched", ("已切换语言（部分文本重启后完全生效）", "已切換語言（部分文本重啟後完全生效）", "Language switched (some text applies after restart)")),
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
        ("del_cat_confirm", ("确定删除分类「{}」？", "確定刪除分類「{}」？", "Delete category \"{}\"?")),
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
