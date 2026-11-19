//! 游戏库页面（E9-T01/02 + B4/B5）：查询层桥接 GTK。
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub struct GameEntry {
    pub item_id: String,
    pub external_id: String,
    pub game_id: Option<String>,
    pub title: String,
    pub source_kind: String,
    pub source_display: String,
    pub is_favorite: bool,
    pub play_count: i64,
    pub total_duration: i64,
    pub added_at: String,
    pub last_played: String,
    pub cover_path: Option<String>,
    pub rom_path: Option<String>,
    pub tags: Vec<String>,
}

/// B4 排序：0=最近游玩（last_played 降序，ISO 字符串字典序即时间序） 1=标题 A-Z 2=标题 Z-A。
pub fn sort_entries(v: &mut [GameEntry], mode: u32) {
    match mode {
        1 => v.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        2 => v.sort_by(|a, b| b.title.to_lowercase().cmp(&a.title.to_lowercase())),
        3 => v.sort_by(|a, b| b.total_duration.cmp(&a.total_duration)),
        4 => v.sort_by(|a, b| a.added_at.cmp(&b.added_at)),
        _ => v.sort_by(|a, b| b.last_played.cmp(&a.last_played)),
    }
}

/// B4 实时过滤：标题包含（大小写不敏感，空白查询 = 全量）。
pub fn filter_by_title(v: &[GameEntry], q: &str) -> Vec<GameEntry> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return v.to_vec();
    }
    v.iter()
        .filter(|e| e.title.to_lowercase().contains(&q))
        .cloned()
        .collect()
}


/// T3b 标签过滤：选中标签名命中该条目的 tags（空 = 全量）。
pub fn filter_by_tag(v: &[GameEntry], tag: Option<&str>) -> Vec<GameEntry> {
    let Some(t) = tag.filter(|s| !s.trim().is_empty()) else { return v.to_vec(); };
    let t = t.trim().to_lowercase();
    v.iter()
        .filter(|e| e.tags.iter().any(|x| x.to_lowercase() == t))
        .cloned()
        .collect()
}
/// 库网格视图状态（B4/B5）：全量缓存 + 搜索/排序 + 计数 + 空库引导。
#[derive(Clone)]
pub struct GamesView {
    pub store: gio::ListStore,
    pub all: Rc<RefCell<Vec<GameEntry>>>,
    pub entries: Rc<RefCell<Vec<GameEntry>>>,
    pub covers: Rc<RefCell<Vec<Option<String>>>>,
    pub count: gtk::Label,
    pub search: Rc<RefCell<String>>,
    pub sort: Rc<RefCell<u32>>,
    pub filters: Rc<RefCell<(Option<String>, bool, Option<String>)>>,
    pub guide: gtk::Box,
    /// 视图模式：true=列表（D9 切换，持久化 lib_layout）
    pub layout_list: std::cell::Cell<bool>,
    pub grid: gtk::GridView,
    /// 列表视图（D9 网格/列表切换；同 store 单列文字工厂）
    pub list: gtk::ListView,
}

impl GamesView {
    /// 从 DB 按当前来源/收藏筛选重取全量（后台线程），回主线程后 apply()。
    pub fn reload(&self) {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<GameEntry>>();
        let (src, fav, _tag) = self.filters.borrow().clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            if let Ok(rt) = rt {
                rt.block_on(async {
                    let url = db_url();
                    if let Ok(pool) = hermit_db::connect(&url).await {
                        let rows =
                            hermit_db::games_ui::list_games(&pool, src.as_deref(), fav, 200)
                                .await
                                .unwrap_or_default();
                        // Steam 条目确保封面缓存（loader 线程内阻塞下载，失败回落文字卡片）
                        let covers_dir = hermit_steam::covers::covers_dir(std::path::Path::new(
                            &format!(
                                "{}/hermitix-lobby",
                                std::env::var("APPDATA").unwrap_or_default()
                            ),
                        ));
                        // ROM 条目预取：路径（启动用）+ 本地封面（同目录同名图片，零网络约定）
                        let tag_map = hermit_db::games_ui::game_tag_map(&pool).await.unwrap_or_default();
                        let rom_paths: std::collections::HashMap<
                            String,
                            (String, Option<String>),
                        > = {
                            let mut map = std::collections::HashMap::new();
                            for r in &rows {
                                if r.source_kind != "steam" {
                                    if let Ok(Some(p)) =
                                        hermit_db::games_ui::rom_path_for_item(&pool, &r.item_id)
                                            .await
                                    {
                                        let cover =
                                            hermit_db::games_ui::local_cover_for_rom(&p);
                                        map.insert(r.item_id.clone(), (p, cover));
                                    }
                                }
                            }
                            map
                        };
                        let entries: Vec<GameEntry> = rows
                            .into_iter()
                            .map(|r| {
                                let cover = if r.source_kind == "steam" {
                                    hermit_steam::covers::ensure_cached(
                                        &r.external_id,
                                        &covers_dir,
                                    )
                                    .map(|p| p.to_string_lossy().to_string())
                                } else {
                                    rom_paths.get(&r.item_id).and_then(|(_, c)| c.clone())
                                };
                                let rom_path =
                                    rom_paths.get(&r.item_id).map(|(p, _)| p.clone());
                                GameEntry {
                                    item_id: r.item_id,
                                    external_id: r.external_id,
                                    tags: tag_map.get(r.game_id.as_deref().unwrap_or("")).cloned().unwrap_or_default(),
                                    game_id: r.game_id,
                                    title: r.title,
                                    source_kind: r.source_kind,
                                    source_display: r.source_display,
                                    is_favorite: r.is_favorite,
                                    play_count: r.play_count,
                                    total_duration: r.total_duration,
                                    added_at: r.added_at,
                                    last_played: r.last_played.unwrap_or_default(),
                                    cover_path: cover,
                                    rom_path,
                                }
                            })
                            .collect();
                        let _ = tx.send(entries);
                    }
                });
            }
        });
        let view = self.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
            match rx.try_recv() {
                Ok(rows) => {
                    *view.all.borrow_mut() = rows;
                    view.apply();
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    /// 用缓存 all 应用 搜索/排序 → 网格 + 计数 + 空库引导（纯客户端，实时）。
    pub fn apply(&self) {
        let q = self.search.borrow().to_lowercase();
        let sort_mode = *self.sort.borrow();
        let mut rows = filter_by_title(&self.all.borrow(), &q);
        let (_, _, tag) = self.filters.borrow().clone();
        rows = filter_by_tag(&rows, tag.as_deref());
        sort_entries(&mut rows, sort_mode);
        self.store.remove_all();
        // 契约：先填充 RefCell，再向 store 追加。append 触发 items-changed
        // → GtkGridView 可能同步执行工厂 bind 回调，回调读同一 RefCell；
        // 在持有 borrow_mut 期间 append 会 panic「RefCell already mutably borrowed」，
        // 而工厂回调跨 FFI 无法 unwind → abort(0xC0000409)。顺序即安全边界。
        {
            let mut cell = self.entries.borrow_mut();
            let mut covers = self.covers.borrow_mut();
            cell.clear();
            covers.clear();
            for e in &rows {
                cell.push(e.clone());
                covers.push(e.cover_path.clone());
            }
        }
        for e in &rows {
            let fav = if e.is_favorite { "\u{2605} " } else { "" };
            let text = format!("{fav}{}\n{}", e.title, e.source_display);
            self.store.append(&gtk::StringObject::new(&text));
        }
        let total = self.all.borrow().len();
        let count_text = if q.is_empty() {
            format!("共 {total} 款")
        } else {
            format!("匹配 {} / 共 {total} 款", rows.len())
        };
        self.count.set_text(&count_text);
        // 空库引导：整库为空 → 隐藏网格显示引导；仅搜索无匹配 → 计数标签已说明
        let empty = total == 0;
        self.grid.set_visible(!empty && self.layout_list.get() == false);
        self.list.set_visible(!empty && self.layout_list.get());
        self.guide.set_visible(empty);
        self.guide.set_visible(empty);
    }
}

fn db_url() -> String {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| String::from("."));
    let dir = std::path::Path::new(&base).join("hermitix-lobby");
    std::fs::create_dir_all(&dir).ok();
    format!("sqlite://{}/hermit.db?mode=rwc", dir.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(title: &str, last: &str) -> GameEntry {
        GameEntry {
            item_id: String::from(title),
            external_id: String::new(),
            game_id: None,
            title: String::from(title),
            source_kind: String::from("rom_directory"),
            source_display: String::from("ROM"),
            is_favorite: false,
            play_count: 0,
            total_duration: 0,
            added_at: String::new(),
            last_played: String::from(last),
            cover_path: None,
            rom_path: None,
            tags: Vec::new(),
        }
    }

    #[test]
    fn sorts_recent_then_titles() {
        let mut v = vec![
            e("b", "2026-01-02T00:00:00.000Z"),
            e("a", ""),
            e("c", "2026-01-01T00:00:00.000Z"),
        ];
        sort_entries(&mut v, 0);
        assert_eq!(v[0].title, "b");
        assert_eq!(v[1].title, "c");
        assert_eq!(v[2].title, "a");
        let mut v = vec![e("b", ""), e("A", ""), e("c", "")];
        sort_entries(&mut v, 1);
        assert_eq!(v[0].title, "A");
        assert_eq!(v[2].title, "c");
        sort_entries(&mut v, 2);
        assert_eq!(v[0].title, "c");
        assert_eq!(v[2].title, "A");
    }

    #[test]
    fn filters_title_case_insensitive() {
        let v = vec![e("Sonic", ""), e("Mario", "")];
        assert_eq!(filter_by_title(&v, "son").len(), 1);
        assert_eq!(filter_by_title(&v, "  ").len(), 2);
        assert_eq!(filter_by_title(&v, "zelda").len(), 0);
    }

    #[test]
    fn filters_by_tag_name() {
        let mut a = e("Contra", "");
        a.tags = vec![String::from("通关"), String::from("双人")];
        let mut b = e("Sonic", "");
        b.tags = vec![String::from("竞速")];
        let c = e("Mario", "");
        let v = vec![a, b, c];
        assert_eq!(filter_by_tag(&v, None).len(), 3, "空 = 全量");
        assert_eq!(filter_by_tag(&v, Some("")).len(), 3, "空白 = 全量");
        assert_eq!(filter_by_tag(&v, Some("通关")).len(), 1);
        assert_eq!(filter_by_tag(&v, Some("  双人 ")).len(), 1, "trim 后命中");
        assert_eq!(filter_by_tag(&v, Some("rpg")).len(), 0);
        assert_eq!(filter_by_tag(&v, Some("RPG")).len(), 0, "大小写不敏感仍无命中");
    }
}
