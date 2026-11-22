//! 三语言字符串表（简中/繁中/英文）。语言存 config.json 的 "lang"。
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
        ("tagline", ("图片浏览器 · 图片管理器", "圖片瀏覽器 · 圖片管理器", "Image browser · manager")),
        ("server_addr", ("服务端地址", "伺服器位址", "Server address")),
        ("username", ("用户名", "使用者名稱", "Username")),
        ("password", ("密码", "密碼", "Password")),
        ("sidebar_toggle", ("侧栏", "側欄", "Sidebar")),
        ("export", ("导出", "匯出", "Export")),
        ("export_done", ("导出完成：{} 张 → {}", "匯出完成：{} 張 → {}", "Exported {} to {}")),
        ("export_sel", ("先选中图片", "先選中圖片", "Select photos first")),
        ("login", ("登 录", "登 入", "Sign in")),
        ("login_title", ("登录你的图库", "登錄你的圖庫", "Sign in to your gallery")),
        ("feat_anno", ("图片批注 · 分类 · 一键导出", "圖片批註 · 分類 · 一鍵匯出", "Annotate · categorize · export")),
        ("feat_upload", ("拖拽/多选上传 · 全屏浏览", "拖曳/多選上傳 · 全螢幕瀏覽", "Drag upload · fullscreen")),
        ("feat_3l3t", ("三语言 · 三皮肤 · 局域网直连", "三語言 · 三外觀 · 區網直連", "3 languages · 3 themes · LAN")),
        ("theme_dark", ("暗色", "暗色", "Dark")),
        ("theme_light", ("亮色", "亮色", "Light")),
        ("theme_ocean", ("海雾", "海霧", "Ocean")),
        ("logging_in", ("登录中…", "登入中…", "Signing in…")),
        ("login_failed", ("登录失败：{}", "登入失敗：{}", "Sign-in failed: {}")),
        ("err_empty", ("地址/账号/密码均不能为空", "位址/帳號/密碼均不可為空", "Address/account/password required")),
        ("refresh", ("刷新", "重新整理", "Refresh")),
        ("upload", ("上传", "上傳", "Upload")),
        ("select_all", ("全选", "全選", "Select all")),
        ("account", ("账号 ▾", "帳號 ▾", "Account ▾")),
        ("logout", ("登出", "登出", "Sign out")),
        ("language", ("语言", "語言", "Language")),
        ("theme", ("皮肤", "外觀", "Theme")),
        ("theme_dark", ("暗色", "暗色", "Dark")),
        ("theme_light", ("亮色", "亮色", "Light")),
        ("theme_ocean", ("海雾", "海霧", "Ocean")),
        ("cats_title", ("分类", "分類", "Categories")),
        ("all", ("全部", "全部", "All")),
        ("uncategorized", ("未分类", "未分類", "Uncategorized")),
        ("dates_title", ("日期", "日期", "Dates")),
        ("albums_title", ("相册", "相簿", "Albums")),
        ("add_category", ("＋ 新建分类…", "＋ 新建分類…", "＋ New category…")),
        ("new_category", ("新建分类", "新建分類", "New category")),
        ("rename_category", ("重命名分类", "重新命名分類", "Rename category")),
        ("category_name", ("分类名称", "分類名稱", "Category name")),
        ("create", ("创 建", "建 立", "Create")),
        ("save", ("保 存", "保 存", "Save")),
        ("cancel", ("取 消", "取 消", "Cancel")),
        ("ok", ("确 定", "確 定", "OK")),
        ("del_photo_title", ("删除照片", "刪除照片", "Delete photo")),
        ("del_photo_detail", ("照片将从图库与磁盘中删除（含批注/标签/相册归属），此操作不可撤销。", "照片將從圖庫與磁碟中刪除（含批註/標籤/相冊歸屬），此操作不可撤銷。", "The photo will be removed from the gallery and disk (annotations, tags, album links included). This cannot be undone.")),
        ("del_photo_btn", ("删 除", "刪 除", "Delete")),
        ("del_photo_done", ("已删除照片", "已刪除照片", "Photo deleted")),
        ("sel_delete", ("删除所选", "刪除所選", "Delete selected")),
        ("batch_del_title", ("批量删除照片", "批量刪除照片", "Batch delete photos")),
        ("batch_del_detail", ("所选照片将从图库与磁盘中删除（含批注/标签/相册归属），此操作不可撤销。", "所選照片將從圖庫與磁碟中刪除（含批註/標籤/相冊歸屬），此操作不可撤銷。", "Selected photos will be removed from the gallery and disk. This cannot be undone.")),