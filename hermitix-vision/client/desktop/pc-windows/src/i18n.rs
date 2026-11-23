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
        ("batch_del_done", ("已删除所选：成功 {} 失败 {}", "已刪除所選：成功 {} 失敗 {}", "Deleted {}, failed {}")),
        ("new_album", ("新建相册", "新建相冊", "New album")),
        ("rename_album", ("重命名相册", "重命名相冊", "Rename album")),
        ("album_name", ("相册名称", "相冊名稱", "Album name")),
        ("album_name_empty", ("名称不能为空", "名稱不能為空", "Name cannot be empty")),
        ("album_saved", ("相册已保存", "相冊已保存", "Album saved")),
        ("del_album_title", ("删除相册", "刪除相冊", "Delete album")),
        ("del_album_detail", ("相册将被删除（照片保留），此操作不可撤销。", "相冊將被刪除（照片保留），此操作不可撤銷。", "The album will be deleted (photos are kept). This cannot be undone.")),
        ("del_album_done", ("相册已删除", "相冊已刪除", "Album deleted")),
        ("add_to_album", ("加入相册", "加入相冊", "Add to album")),
        ("remove_from_album", ("移出相册", "移出相冊", "Remove from album")),
        ("album_added", ("已加入相册", "已加入相冊", "Added to album")),
        ("album_removed", ("已移出相册", "已移出相冊", "Removed from album")),
        ("delete", ("删 除", "刪 除", "Delete")),
        ("rename", ("重命名", "重新命名", "Rename")),
        ("category_name_empty", ("分类名不能为空", "分類名不可為空", "Category name required")),
        ("create_failed", ("创建失败：{}", "建立失敗：{}", "Create failed: {}")),
        ("search_ph", ("搜索文件名 / 批注内容…（Enter）", "搜尋檔名 / 批註內容…（Enter）", "Search filenames / notes… (Enter)")),
        ("search_annos", ("搜索批注内容", "搜尋批註內容", "Search notes")),
        ("view_label", ("视图：{}", "檢視：{}", "View: {}")),
        ("view_large", ("大", "大", "Large")),
        ("view_medium", ("中", "中", "Medium")),
        ("view_small", ("小", "小", "Small")),
        ("detail_title", ("照片详情", "照片詳情", "Photo details")),
        ("annotations_n", ("批注（{} 条）", "批註（{} 條）", "Notes ({} )")),
        ("no_annotations", ("暂无批注", "暫無批註", "No notes yet")),
        ("back_esc", ("← 返回 (Esc)", "← 返回 (Esc)", "← Back (Esc)")),
        ("viewer_hint", ("拖拽=区域批注 · N=整图批注 · Esc=返回 · ←/→=切换 · +/-/0=缩放 · R=旋转 · F=全屏 · Del=删除", "拖曳=區域批註 · N=整圖批註 · Esc=返回 · ←/→=切換 · +/-/0=縮放 · R=旋轉 · F=全螢幕 · Del=刪除", "Drag=region note · N=whole note · Esc=back · arrows=switch · zoom · R=rotate · F=fullscreen · Del=delete")),
        ("annos_empty", ("无批注——N 键整图或拖拽图片添加", "無批註——N 鍵整圖或拖拽圖片添加", "No notes - press N or drag on image")),
        ("loading_original", ("原图加载中…", "原圖載入中…", "Loading original…")),
        ("anno_entry_ph", ("批注内容（支持 **粗体** *斜体* ~~删除~~ `代码`），Enter 保存", "批註內容（支援 **粗體** *斜體* ~~刪除~~ `程式碼`），Enter 儲存", "Note (**bold** *italic* ~~strike~~ `code`), Enter to save")),
        ("save_btn", ("保 存", "保 存", "Save")),
        ("whole_anno_hint", ("整图批注：输入内容后 Enter 保存", "整圖批註：輸入內容後 Enter 儲存", "Whole-image note: type, Enter to save")),
        ("region_anno_hint", ("区域批注 {}%×{}%：输入内容后 Enter 保存", "區域批註 {}%×{}%：輸入內容後 Enter 儲存", "Region note {}%×{}%: type, Enter to save")),
        ("anno_saving", ("保存中…", "儲存中…", "Saving…")),
        ("anno_saved", ("批注已保存（服务端持久化）", "批註已儲存（伺服器持久化）", "Note saved (server-persisted)")),
        ("anno_empty", ("批注内容为空", "批註內容為空", "Note text is empty")),
        ("anno_cancelled", ("已取消", "已取消", "Cancelled")),
        ("anno_deleted", ("批注已删除", "批註已刪除", "Note deleted")),
        ("anno_failed", ("失败：{}", "失敗：{}", "Failed: {}")),
        ("anno_edit_hint", ("修改内容后 Enter 保存", "修改內容後 Enter 儲存", "Edit text, Enter to save")),
        ("mark_added", ("已加入「{}」：+{} 张", "已加入「{}」：+{} 張", "Added to {}: +{}")),
        ("mark_removed", ("已移出「{}」：{} 张", "已移出「{}」：{} 張", "Removed from {}: {}")),
        ("mark_category", ("标记到分类", "標記到分類", "Mark in category")),
        ("unmark_category", ("移出该分类", "移岀該分類", "Remove from category")),
        ("mark_no_category", ("当前图库暂无分类——请先在侧栏创建", "目前圖庫沒有分類——請先在側欄建立", "No categories in this gallery yet - create one in the sidebar")),
        ("no_selection", ("先选中图片（点击/框选/Ctrl+A）", "先選中圖片（點擊/框選/Ctrl+A）", "Select photos first (click/rubber-band/Ctrl+A)")),
        ("key_unbound", ("数字键 {} 未绑定分类", "數字鍵 {} 未綁定分類", "Key {} not bound")),
        ("uploading", ("上传中 {}/{}：{}", "上傳中 {}/{}：{}", "Uploading {}/{}: {}")),
        ("upload_done", ("上传完成：成功 {} 失败 {}", "上傳完成：成功 {} 失敗 {}", "Upload done: ok {} failed {}")),
        ("upload_fail_one", ("上传失败 {}: {}", "上傳失敗 {}: {}", "Upload failed {}: {}")),
        ("skip_non_image", ("跳过非图片：{}", "跳過非圖片：{}", "Skipped non-image: {}")),
        ("read_fail", ("读取失败 {}: {}", "讀取失敗 {}: {}", "Read failed {}: {}")),
        ("photos_received", ("照片到达：{} 张", "照片到達：{} 張", "Photos received: {}")),
        ("library_loaded", ("图库加载完成：{} 张", "圖庫載入完成：{} 張", "Library loaded: {} photos")),
        ("login_ok_loading", ("登录成功，加载图库…", "登入成功，載入圖庫…", "Signed in, loading library…")),
        ("categories_head", ("分类（右键=重命名/删除）", "分類（右鍵=重新命名/刪除）", "Categories (right-click: rename/delete)")),
        ("convert_title", ("格式转换", "格式轉換", "Convert format")),
        ("conv_jpg", ("转 JPG q85", "轉 JPG q85", "To JPG q85")),
        ("conv_png", ("转 PNG", "轉 PNG", "To PNG")),
        ("conv_norm", ("规格化 宽1024", "規格化 寬1024", "Normalize w1024")),
        ("converting", ("转换中…", "轉換中…", "Converting…")),
        ("convert_done", ("{}派生图 {}", "{}衍生圖 {}", "{} derived {}")),
        ("convert_failed", ("转换失败：{}", "轉換失敗：{}", "Convert failed: {}")),
        ("fullscreen_hint", ("全屏中：F/Esc 退出", "全螢幕中：F/Esc 退出", "Fullscreen: F/Esc to exit")),
        ("open_photo", ("打开", "開啟", "Open")),
        ("add_to", ("加入分类", "加入分類", "Add to category")),
        ("remove_from", ("移出分类", "移出分類", "Remove from category")),
        ("hotkey", ("快捷键", "快捷鍵", "Shortcut")),
        ("photo_anno_count", ("{} 批注", "{} 批註", "{} notes")),
        ("delete_category_confirm", ("删除分类「{}」？分类下的照片会变为未分类。", "刪除分類「{}」？分類下的照片會變為未分類。", "Delete category \"{}\"? Its photos become uncategorized.")),
        ("view_menu", ("视图", "檢視", "View")),
        ("mode_grid", ("平铺", "平鋪", "Grid")),
        ("mode_list", ("列表", "列表", "List")),
        ("batch_select", ("选择", "選擇", "Select")),
        ("gallery", ("图库", "圖庫", "Gallery")),
        ("new_gallery", ("＋ 新建图库…", "＋ 新建圖庫…", "+ New gallery…")),
        ("gallery_name", ("图库名称", "圖庫名稱", "Gallery name")),
        ("gallery_created", ("图库已创建：{}", "圖庫已創建：{}", "Gallery created: {}")),
        ("tags_title", ("标签", "標籤", "Tags")),
        ("tag_ph", ("输入标签，Enter 添加", "輸入標籤，Enter 新增", "Tag, Enter to add")),
        ("add_tag", ("添加", "新增", "Add")),
        ("sel_count", ("已选 {} 张", "已選 {} 張", "{} selected")),
        ("sel_clear", ("清空", "清空", "Clear")),
        ("sel_filter", ("筛选", "篩選", "Filter")),
        ("sel_f_all", ("全部照片", "全部照片", "All")),
        ("sel_f_checked", ("已勾选", "已勾選", "Checked")),
        ("sel_f_unchecked", ("未勾选", "未勾選", "Unchecked")),
        ("sel_f_in", ("已在目标分类", "已在目標分類", "In target category")),
        ("sel_f_out", ("未在目标分类", "未在目標分類", "Not in target")),
        ("sel_target", ("目标分类", "目標分類", "Target")),
        ("sel_target_none", ("未选择", "未選擇", "none")),
        ("sel_target_clear", ("（不设目标）", "（不設目標）", "(no target)")),
        ("sel_join", ("加入分类", "加入分類", "Add to category")),
        ("sel_exit", ("退出选择", "退出選擇", "Exit")),
        ("sel_need_target", ("请先选择目标分类", "請先選擇目標分類", "Pick a target category first")),
        ("sel_empty", ("尚未勾选任何照片", "尚未勾選任何照片", "No photos checked")),
        ("no_photos_hint", ("当前过滤无照片——试试清除过滤器或切换图库", "當前過濾無照片——試試清除過濾器或切換圖庫", "No photos match the current filter")),
        ("upload_too_large", ("文件超过 50MB 上限，已跳过：{}", "檔案超過 50MB 上限，已跳過：{}", "File exceeds 50MB limit, skipped: {}")),
        ("upload_bad_ext", ("不支持的图片格式，已跳过：{}（扩展名 .{}）", "不支援的圖片格式，已跳過：{}（副檔名 .{}）", "Unsupported image format, skipped: {} (extension .{})")),
        ("img_filter_name", ("图片文件", "圖片檔案", "Image files")),
        ("err_bad_url", ("服务器地址无效（应以 http:// 或 https:// 开头，或直接填 IP:端口）", "伺服器位址無效（應以 http:// 或 https:// 開頭，或直接填 IP:連接埠）", "Invalid server address (start with http:// or https://, or use IP:port)")),
        ("all_files", ("所有文件", "所有檔案", "All files")),
        ("rotated_hint", ("已旋转 {}°（仅本次查看，重开还原）", "已旋轉 {}°（僅本次查看，重開還原）", "Rotated {}° (view only, resets on reopen)")),
        ("upload_in_progress", ("已有上传任务进行中，请稍候", "已有上傳任務進行中，請稍候", "Upload already in progress")),
        ("load_failed", ("原图加载失败（网络或文件不可用）——Esc 返回后重进可重试", "原圖載入失敗（網路或檔案不可用）——Esc 返回後重進可重試", "Failed to load image (network or file unavailable) - go back and reopen to retry")),
        ("tag_delete", ("删除标签", "刪除標籤", "Delete tag")),
        ("tag_delete_detail", ("将从全部照片移除该标签，不可恢复。", "將從全部照片移除該標籤，不可復原。", "Removes this tag from all photos. Cannot be undone.")),
        ("tag_deleted", ("标签已删除", "標籤已刪除", "Tag deleted")),
        ("session_expired", ("登录态已过期，请重新登录", "登入態已過期，請重新登入", "Session expired - please sign in again")),
        ("server_unreachable", ("无法连接服务器", "無法連線伺服器", "Cannot reach the server")),
        ("lang_restart_hint", ("语言已切换——重启应用后全部界面更新", "語言已切換——重啟應用後全部介面更新", "Language switched - restart the app to update all labels")),
        ("del_anno_title", ("删除批注", "刪除批註", "Delete note")),
        ("del_anno_detail", ("批注删除后不可恢复。确定删除吗？", "批註刪除後不可恢復。確定刪除嗎？", "The note cannot be recovered after deletion. Delete it?")),
        ("close_guard_title", ("有未保存的批注", "有未儲存的批註", "Unsaved annotations")),
        ("close_guard_detail", ("窗口关闭将丢失正在编辑的批注内容。确定关闭吗？", "視窗關閉將遺失正在編輯的批註內容。確定關閉嗎？", "Closing will discard the annotation being edited. Close anyway?")),
        ("close_anyway", ("仍然关闭", "仍然關閉", "Close anyway")),
        ("feat_annot", ("✓  图片批注 · 分类 · 一键导出", "✓  圖片批註 · 分類 · 一鍵匯出", "✓  Notes · Categories · Export")),
        ("feat_3lang", ("✓  三语言 · 三皮肤 · 局域网直连", "✓  三語言 · 三皮膚 · 區域網路直連", "✓  3 languages · 3 themes · LAN")),
        ("batch_done", ("批量加入完成：新增 {} 张，{} 张原本已在", "批量加入完成：新增 {} 張，{} 張原本已在", "Added {}, {} were already in")),
        ("batch_moved", ("批量移动完成：成功 {} 张，失败 {} 张", "批量移動完成：成功 {} 張，失敗 {} 張", "Moved {}, failed {}")),
    ].into_iter().collect();
    TABLE.set(m).ok();
}
