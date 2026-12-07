//! 图片域页 类型层（2026-12-07 规则 22 从 vision.rs 拆出）：DTO/enum/请求-事件/ViewMode + 纯函数族。
//! GTK 无关（除 VisionRequestFn 类型别名），单测不构造控件。纪律见母文件 vision.rs。

use std::rc::Rc;

/// 时间线单行投影（域 PhotoBrief 的 UI 镜像：id + 拍摄时间 + 收藏标记；
/// 尺寸/格式等详情列只在查看器呈示——网格磁贴保持轻量）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoItem {
    /// 服务端 photo id（原样透传，禁本地再造标识）。
    pub id: String,
    /// 拍摄时间（ISO 串原样；None=服务端未记录）。
    pub taken_at: Option<String>,
    /// 本地收藏置顶标记（服务端无 favorite 实证、不同步，T-VIS-02）。
    pub favorite: bool,
}

/// 查看器详情投影（域 PhotoDetailDto 的 UI 镜像：解说兜底源=批注全文，
/// VIS-16/T-VIS-05 服务端无 description 字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoDetailView {
    pub id: String,
    pub taken_at: Option<String>,
    /// 宽高（像素；服务端皆空=None）。
    pub dimensions: Option<String>,
    pub format: Option<String>,
    /// 分类名清单（服务端聚合）。
    pub categories: Vec<String>,
    /// 批注条数（解说/标注）。
    pub annotations: usize,
}

/// 筛选维度（相册=galleryId / 分类=categoryId；服务端 query 键名由 app 桥映射）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Album,
    Category,
    /// 标签（仅浏览态标识；无时间线过滤端点，行点击显式告知）。
    Tag,
}

/// 回收站行投影（本地镜像；purge 剩余天数 None=不可解析；expiring=≤7 天含已过期）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashRowView {
    pub id: String,
    pub deleted_at: Option<String>,
    pub days_remaining: Option<i64>,
    pub expiring_soon: bool,
}

/// 图片域请求（RT-11 同款两变体 + 查看器开合；域层执行归 app 桥）。
#[derive(Debug, Clone)]
pub enum VisionRequest {
    /// 刷新（offset=0 重取；缓存优先由域函数承担）。
    Refresh,
    /// 追加一页（offset 由 app 桥维护，UI 不识分页语义）。
    LoadMore,
    /// 打开查看器（详情 + 原图字节）。
    OpenPhoto { id: String },
    /// 浏览相册清单（缓存优先：本地空才回源）。
    BrowseAlbums,
    /// 浏览分类清单（同上）。
    BrowseCategories,
    /// 选中浏览行 → 按该维度筛选时间线（相册=galleryId / 分类=categoryId）。
    SetFilter {
        kind: FilterKind,
        id: String,
        label: String,
    },
    /// 清除筛选 → 回全量时间线。
    ClearFilter,
    /// 上传单文件（FileDialog 选出的本机路径；上传域函数归 app 桥）。
    UploadFile { path: String },
    /// 删除照片（D-VIS-01：服务端硬删 + 本地软删镜像；查看器内两步确认后发）。
    DeletePhoto { id: String },
    /// 浏览回收站（本地镜像清单；D-VIS-01 客户端兜底读口）。
    BrowseTrash,
    /// 还原照片（仅本地元数据级；恒带降级标记，禁虚假承诺）。
    RestorePhoto { id: String },
    /// 清理已到期镜像（本地硬删；服务端已在删除时销毁，此乃本地收口）。
    PurgeExpired,
    /// 新建相册（域 create_album：服务端先行取名，同事务镜像）。
    CreateAlbum { name: String },
    /// 重命名相册（选中行；域 rename_album）。
    RenameAlbum { id: String, name: String },
    /// 删除相册（选中行；域 delete_album，不删照片本体）。
    DeleteAlbum { id: String },
    /// 把查看器中的照片加入相册（目标=当前筛选相册；域 add_album_photo）。
    AddPhotoToAlbum { album_id: String, photo_id: String },
    /// 把查看器中的照片移出相册（域 remove_album_photo）。
    RemovePhotoFromAlbum { album_id: String, photo_id: String },
    /// 新建分类（域 create_category：color 暂不走 UI，None=服务端默认）。
    CreateCategory { name: String },
    /// 重命名分类（选中行；域 update_category）。
    RenameCategory { id: String, name: String },
    /// 删除分类（选中行；域 delete_category，不删照片本体）。
    DeleteCategory { id: String },
    /// 把查看器中的照片打上当前筛选分类（域 mark_category_photos 单片包装）。
    MarkPhotoCategory {
        category_id: String,
        photo_id: String,
    },
    /// 把查看器中的照片移出当前筛选分类（域 unmark_category_photo）。
    UnmarkPhotoCategory {
        category_id: String,
        photo_id: String,
    },
    /// 给查看器中的照片打标签（域 add_photo_tags；标签不存在即新建语义归域）。
    AddPhotoTags { photo_id: String, tags: Vec<String> },
    /// 开始放映（桥用当前时间线 items 建域 SlideshowSession；空时间线=显式失败）。
    StartSlideshow,
    /// 播放/暂停切换（域 session.toggle；空会话=显式失败）。
    SlideshowToggle,
    /// 上一张/下一张（域 prev/next；循环语义归域）。
    SlideshowStep { forward: bool },
    /// 退出放映（域 stop；UI 回时间线）。
    SlideshowStop,
    /// 放映 tick（UI 500ms 打点；delta 归域计时，UI 不识放映语义）。
    SlideshowTick { delta_ms: u64 },
    /// 提交放映配置（五项 UI 可控：间隔秒/乱序/循环/解说/淡切；其余域默认）。
    SlideshowConfig {
        interval_secs: u32,
        shuffle: bool,
        loop_on: bool,
        captions_on: bool,
        fade: bool,
    },
    /// 浏览图库标签清单（域 fetch_gallery_tags；gallery_id=当前筛选或默认图库）。
    LoadGalleryTags { gallery_id: String },
    /// 新建图库标签（域 create_gallery_tag：同名幂等；name 本地预检禁空/超长/分隔符）。
    CreateGalleryTag { gallery_id: String, name: String },
    /// 删除图库标签（域 delete_tag：级联解绑 photo_tag；服务端 404=不存在）。
    DeleteGalleryTag { tag_id: String },
    /// 批量加入相册（选中集+当前筛选相册；域 batch_add_to_album）。
    BatchAddToAlbum { photo_ids: Vec<String> },
    /// 批量移出相册（选中集+当前筛选相册；域 batch_remove_from_album）。
    BatchRemoveFromAlbum { photo_ids: Vec<String> },
    /// 批量删除（选中集；域 batch_delete_photos；D-VIS-01 服务端硬删）。
    BatchDeletePhotos { photo_ids: Vec<String> },
}

/// 图片域事件（app 桥 → UI 回合）。
#[derive(Debug, Clone)]
pub enum VisionEvent {
    /// 一页就绪（appended=false=刷新首屏 / true=追加）。
    PageLoaded {
        items: Vec<PhotoItem>,
        appended: bool,
    },
    /// 缩略图落盘（磁贴换图；path=缓存文件绝对路径）。
    ThumbReady { id: String, path: String },
    /// 详情就绪（原图下载前的即时呈现）。
    DetailReady { detail: PhotoDetailView },
    /// 原图就绪（查看器换图）。
    OriginalReady { path: String },
    /// 筛选已应用（桥确认后才入 UI 态——禁请求即画横幅的假状态）。
    FilterApplied {
        kind: FilterKind,
        id: String,
        label: String,
    },
    /// 筛选已清除（恢复全量）。
    FilterCleared,
    /// 上传开始（人读文件名）。
    UploadStarted { name: String },
    /// 上传成功（服务端 Photo 实体已建；UI 自动回刷时间线）。
    UploadDone { name: String, photo_id: String },
    /// 上传失败（本地预检/IO/服务端终态；文案供 UI 直接展示）。
    UploadFailed { name: String, message: String },
    /// 照片已删（服务端确认销毁 + 本地镜像落成；UI 关查看器并回刷）。
    PhotoDeleted { id: String },
    /// 回收站清单就绪（本地镜像行投影）。
    TrashLoaded { rows: Vec<TrashRowView> },
    /// 照片已还原（notice=降级文案原样展示，禁改写）。
    PhotoRestored { id: String, notice: String },
    /// 到期清理完成（count=本地硬删行数）。
    PurgeDone { count: u64 },
    /// 相册清单就绪（行投影：名称 + 照片数；计数缺失=None 不编造）。
    AlbumsLoaded { rows: Vec<BrowseRow> },
    /// 分类清单就绪（同上）。
    CategoriesLoaded { rows: Vec<BrowseRow> },
    /// 相册写操作结果（op=人读操作名；本地累积先行同域口径；UI 自动回刷相册清单）。
    AlbumMutated { op: String },
    /// 照片加入/移出相册结果（added=true 加入 / false 移出）。
    AlbumMembershipChanged {
        album_id: String,
        photo_id: String,
        added: bool,
    },
    /// 分类写操作结果（op=人读操作名；UI 自动回刷分类清单）。
    CategoryMutated { op: String },
    /// 照片打标/去标分类结果（marked=true 打标 / false 去标）。
    PhotoCategoryChanged {
        category_id: String,
        photo_id: String,
        marked: bool,
    },
    /// 图库标签清单就绪（行投影：名称+照片数；计数缺失=None 不编造）。
    GalleryTagsLoaded { rows: Vec<BrowseRow> },
    /// 标签写操作结果（op=人读操作名；UI 自动回刷标签清单）。
    TagMutated { op: String },
    /// 照片打标签结果（tags=本次生效的标签名清单）。
    PhotoTagsChanged { photo_id: String, tags: Vec<String> },
    /// 放映态（playing/index/total/caption/progress + 当前张 photo_id/缩略图路径；
    /// UI 只渲染不识放映语义——顺序/计时/循环全归域会话）。
    SlideshowState {
        playing: bool,
        index: usize,
        total: usize,
        caption: Option<String>,
        progress: f32,
        photo_id: String,
        thumb_path: Option<String>,
    },
    /// 放映已退出（UI 回时间线态）。
    SlideshowStopped,
    /// 配置已落槽（下次开始放映生效；v1 不做热切换）。
    SlideshowConfigSaved { interval_secs: u32 },
    /// 批量操作完成（op=人读操作名；count=实际处理行数；UI 清选择并回刷）。
    /// 批量操作完成（op=人读操作名；count=成功数；failed=失败数；details=失败明细摘要，
    /// 由 app 侧从 outcomes 生成（前若干条「短id: 原因」，UI 原样透现）。
    BatchDone {
        op: String,
        count: usize,
        failed: usize,
        details: String,
    },
    /// 失败（request=人读请求名，message=服务端/本地原因）。
    Failed { request: String, message: String },
}

/// 浏览行投影（相册/分类共用；count=None=服务端未回计数）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowseRow {
    pub id: String,
    pub name: String,
    pub count: Option<i64>,
}

/// 请求执行器（app 注入）。
pub type VisionRequestFn = Rc<dyn Fn(VisionRequest, async_channel::Sender<VisionEvent>) + 'static>;

/// 图片域上下文（app 组装层注入；None 字段显式未启用由页内反馈）。
#[derive(Clone)]
pub struct VisionPageContext {
    pub on_request: VisionRequestFn,
}

// ====== 页面模式（时间线网格 / 相册清单 / 分类清单） ======

/// 页面模式（浏览态与时间线态互斥显示；筛选应用后回时间线态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// 时间线网格（默认）。
    #[default]
    Timeline,
    /// 相册清单。
    Albums,
    /// 分类清单。
    Categories,
    /// 回收站（本地镜像 + 还原/清理）。
    Trash,
    /// 图库标签清单（M7-h：新建/删除；照片打标签在查看器）。
    Tags,
    /// 幻灯片放映（M7-f：全页叠加层态）。
    Slideshow,
}

// ====== 纯函数（文案/文件名/翻页判据；单测覆盖） ======

/// 磁贴角标（收藏 ★ + 拍摄日；无日期=「未注明日期」——禁编造日期）。
pub fn tile_caption(item: &PhotoItem) -> String {
    let star = if item.favorite { "★ " } else { "" };
    match item
        .taken_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(date) => format!("{star}{date}"),
        None => format!("{star}未注明日期"),
    }
}

/// membership 目标解析（相册+照片齐备才发请求；缺一=None）。
pub fn membership_target(album: Option<String>, photo: Option<String>) -> Option<(String, String)> {
    match (album, photo) {
        (Some(album), Some(photo)) => Some((album, photo)),
        _ => None,
    }
}

/// membership 缺参引导（哪个缺提示哪个；禁假操作）。
pub fn membership_hint(album: Option<String>, photo: Option<String>) -> String {
    match (album, photo) {
        (None, None) => "请先点选相册并打开一张照片".to_string(),
        (None, Some(_)) => "请先点选一个相册（相册列表行）".to_string(),
        (Some(_), None) => "请先打开一张照片（查看器）".to_string(),
        (Some(_), Some(_)) => String::new(),
    }
}

/// 批量计数行（「已选 N 张」；0=空态引导由按钮侧提示）。
pub fn batch_count_line(count: usize) -> String {
    format!("已选 {count} 张")
}

/// 间隔档位 → 秒（DropDown 选位 0..3；越界回落 5 秒域默认档）。
pub fn interval_secs_at(index: u32) -> u32 {
    match index {
        0 => 3,
        1 => 5,
        2 => 10,
        3 => 30,
        _ => 5,
    }
}

/// 放映标题行（第几张/共几张 + 解说兜底文本；无解说=纯计数）。
pub fn slideshow_caption_line(index: usize, total: usize, caption: Option<String>) -> String {
    let base = format!("第 {} / {} 张", index + 1, total);
    match caption {
        Some(text) if !text.trim().is_empty() => format!("{base} · {}", text.trim()),
        _ => base,
    }
}

/// 标签输入解析（顿号/逗号/分号/空白分隔；trim、去重、保序；上限 10 个）。
pub fn parse_tag_list(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in input.split(['、', ',', ';', ' ', '\t', '\n']) {
        let tag = part.trim();
        if tag.is_empty() || out.iter().any(|t| t == tag) {
            continue;
        }
        out.push(tag.to_string());
        if out.len() >= 10 {
            break;
        }
    }
    out
}

/// 标签名 UI 层预检（trim 后：空=拒绝；>64=拒绝；含逗号/分号/顿号=拒绝——csv 分隔符禁入，
/// 与服务端 400/422 对齐；None=不发请求，禁瞎练）。
pub fn tag_guard(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return None;
    }
    if trimmed.contains(',') || trimmed.contains(';') || trimmed.contains('、') {
        return None;
    }
    // 服务端 requireSafeTagName 口径（;; 为 tags_csv 聚合分隔符、| 禁入）——本地同拦，省一次往返。
    if trimmed.contains(";;") || trimmed.contains('|') {
        return None;
    }
    Some(trimmed.to_string())
}

/// 标签行文案（「名称 · N 张」；计数缺失=「名称 · 照片数未同步」不编造）。
pub fn tag_line(row: &BrowseRow) -> String {
    match row.count {
        Some(n) => format!("{} · {n} 张", row.name),
        None => format!("{} · 照片数未同步", row.name),
    }
}
/// 相册名 UI 层守卫（trim 空白=拒绝；None=不发起请求，禁假操作）。
pub fn album_name_guard(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// 空态文案（未加载=引导刷新；显式提示登录/地址缺失由失败回传承担）。
pub fn empty_text() -> String {
    "尚未加载照片（点「刷新」；未登录或未配置服务端地址时将显式失败）".to_string()
}

/// 已到底部文案（短批/空批终止，T-VIS-03：服务端无 total，禁凭不存在的数据算页数）。
pub fn exhausted_text() -> String {
    "已到达底部（服务端未提供总数，按短批终止）".to_string()
}

/// 查看器详情行（维度/格式缺项不编造；分类与批注计数如实）。
pub fn detail_line(detail: &PhotoDetailView) -> String {
    let mut parts: Vec<String> = Vec::new();
    match detail
        .taken_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(date) => parts.push(date.to_string()),
        None => parts.push("未注明日期".to_string()),
    }
    if let Some(dims) = &detail.dimensions {
        parts.push(dims.clone());
    }
    if let Some(format) = &detail.format {
        parts.push(format.clone());
    }
    if !detail.categories.is_empty() {
        parts.push(format!("{} 个分类", detail.categories.len()));
    }
    parts.push(format!("{} 条批注", detail.annotations));
    parts.join(" · ")
}

/// 缩略图缓存文件名（落盘键）：服务端 id trim + `.img`（内容嗅探解码，
/// 扩展名不参与格式判定）；路径分隔/`..`/NUL 拒（防越界写；id 为 UUID 形态）。
pub fn thumb_file_name(id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return None;
    }
    Some(format!("{trimmed}.img"))
}

/// 原图缓存文件名（同 thumb 判据；format 归一小写仅作人读后缀）。
pub fn original_file_name(id: &str, format: Option<&str>) -> Option<String> {
    let ext = format
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(|f| f.trim_start_matches('.').to_ascii_lowercase())
        .filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_alphanumeric()) && f.len() <= 8)
        .unwrap_or_else(|| "img".to_string());
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return None;
    }
    Some(format!("{trimmed}.{ext}"))
}

/// 追加判据（短批/空批终止）：本批不满 limit = 服务端已无更多（T-VIS-03）。
pub fn can_load_more(last_batch_len: usize, limit: usize) -> bool {
    last_batch_len >= limit
}

/// 相册行文案（「名称 · N 张」；计数缺失=「计数未同步」不编造）。
pub fn album_line(row: &BrowseRow) -> String {
    match row.count {
        Some(n) => format!("{} · {n} 张", row.name),
        None => format!("{} · 计数未同步", row.name),
    }
}

/// 分类行文案（同相册口径）。
pub fn category_line(row: &BrowseRow) -> String {
    album_line(row)
}

/// 上传态人行（「上传中：x」/「已上传：x」/「上传失败：x — 原因」）。
pub fn upload_status(name: &str, outcome: Option<Result<(), &str>>) -> String {
    match outcome {
        None => format!("上传中：{name}"),
        Some(Ok(())) => format!("已上传：{name}"),
        Some(Err(message)) => format!("上传失败：{name} — {message}"),
    }
}

/// 路径 → 人读文件名（取末段；空路径=「未命名文件」——禁编造名字）。
pub fn upload_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "未命名文件".to_string())
}

/// 浏览空态文案（相册/分类两态共用人读区分）。
pub fn browse_empty_text(mode: ViewMode) -> String {
    match mode {
        ViewMode::Albums => "暂无相册（点刷新重试；未登录/未配置服务端将显式失败）".to_string(),
        ViewMode::Categories => "暂无分类（点刷新重试；未登录/未配置服务端将显式失败）".to_string(),
        ViewMode::Tags => "暂无标签（上方输入名新建；服务端未配置将显式失败）".to_string(),
        ViewMode::Trash => {
            "回收站为空（本地软删镜像；删除先经服务端确认销毁，D-VIS-01）".to_string()
        }
        ViewMode::Timeline => empty_text(),
        // 放映态无浏览空态文案（面板常驻；兜底文案）。
        ViewMode::Slideshow => "放映中".to_string(),
    }
}

/// 筛选横幅文案（「筛选：{label} · 点此清除」；None=无筛选）。
pub fn filter_banner(label: Option<&str>) -> Option<String> {
    label.map(|text| format!("筛选：{text}（点右侧清除恢复全量）"))
}

/// 回收站行文案（已删时间 + 剩余天数；不可解析/缺失=「期限未知」不编造）。
pub fn trash_row_line(row: &TrashRowView) -> String {
    let deleted = row
        .deleted_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("已删于 {s}"))
        .unwrap_or_else(|| "已删于未知时间".to_string());
    match row.days_remaining {
        Some(days) if days < 0 => format!("{deleted} · 已过期（待清理）"),
        Some(days) => format!("{deleted} · 剩 {days} 天"),
        None => format!("{deleted} · 期限未知"),
    }
}

/// 删除按钮两步确认标签（armed=再点一次即删；D-VIS-01 服务端硬删不可逆）。
pub fn delete_confirm_label(armed: bool) -> &'static str {
    if armed {
        "再点一次确认删除"
    } else {
        "删除"
    }
}

/// 到期清理结果行（0=无到期镜像也明示，禁静默）。
pub fn purge_done_line(count: u64) -> String {
    if count == 0 {
        "无到期镜像需要清理".to_string()
    } else {
        format!("已清理 {count} 条过期镜像")
    }
}

/// 页面计数行（「已加载 N 张」；0=空态文案由调用方落）。
pub fn loaded_count_line(count: usize) -> String {
    if count == 0 {
        empty_text()
    } else {
        format!("已加载 {count} 张")
    }
}

// ====== 图片域页（GTK） ======
