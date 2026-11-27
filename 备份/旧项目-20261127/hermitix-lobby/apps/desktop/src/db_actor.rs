//! SQLite 后台执行器：独立线程 + 当前线程 tokio runtime，主线程以阻塞调用访问。
use std::sync::mpsc;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictRow {
    pub id: i64,
    pub entity: String,
    pub entity_id: String,
    pub payload: Option<String>,
    pub created_at: String,
}

pub enum DbCmd {
    GetSetting(String, mpsc::Sender<Option<String>>),
    SetSetting(String, String, mpsc::Sender<()>),
    ListConflicts(mpsc::Sender<Vec<ConflictRow>>),
    DeleteConflict(i64, mpsc::Sender<()>),
    EnqueueChange { back: mpsc::Sender<()>, entity: String, entity_id: String, op: String, payload: String, version: i64, updated_at: String, force: bool },
    AddSource { back: mpsc::Sender<String>, kind: String, name: String, config: String },
    ListProfiles(mpsc::Sender<Vec<hermit_db::profiles::ProfileRow>>),
    AddProfile { back: mpsc::Sender<String>, name: String, system: String, os: String, exe: String, args_template: String, rom_extensions: String, launch_mode: String },
    UpdateProfile { back: mpsc::Sender<()>, id: String, name: String, system: String, exe: String, args_template: String, rom_extensions: String },
    DeleteProfile(String, mpsc::Sender<()>),
    StartSession { back: mpsc::Sender<String>, item_id: String, device_id: String },
    FindItemByRom(String, mpsc::Sender<Option<String>>),
    ToggleFavorite(String, mpsc::Sender<bool>),
    Stats(mpsc::Sender<hermit_db::games_ui::PlaytimeStats>),
    ListSessions { item_id: String, limit: i64, back: mpsc::Sender<Vec<hermit_db::games_ui::SessionRow>> },
    ListTags(mpsc::Sender<Vec<hermit_db::games_ui::TagRow>>),
    TagsForGame(String, mpsc::Sender<Vec<hermit_db::games_ui::TagRow>>),
    SetGameTags { game_id: String, tag_ids: Vec<String>, back: mpsc::Sender<()> },
    UpsertTag { name: String, color: Option<String>, back: mpsc::Sender<String> },
    DeleteTag(String, mpsc::Sender<()>),
    RenameTag { id: String, name: String, color: Option<String>, back: mpsc::Sender<()> },
    ListRecentSessions(i64, mpsc::Sender<Vec<crate::recent_page::RecentEntry>>),
    EndSession { back: mpsc::Sender<()>, session_id: String, duration_secs: i64 },
    ListSources(mpsc::Sender<Vec<hermit_db::library::SourceRow>>),
    DeleteSource(String, mpsc::Sender<()>),
    Resync,
    GetGameProfile { game_id: String, back: mpsc::Sender<Option<hermit_db::games_ui::GameProfileRow>> },
    GetRomPath { item_id: String, back: mpsc::Sender<Option<String>> },
    GetSourceCounts { back: mpsc::Sender<Vec<(String, i64)>> },
    EditGameProfile { back: mpsc::Sender<Result<(), String>>, game_id: String, title: String, summary: Option<String>, release_date: Option<String>, cover_url: Option<String>, rating: Option<f64> },
    UploadGame { back: mpsc::Sender<Result<(), String>>, game_id: String },
    UploadAllGames { back: mpsc::Sender<Result<usize, String>> },
    AddProfileFull { back: mpsc::Sender<String>, name: String, system: String, exe: String, args_template: String, rom_extensions: String, launch_mode: String },
    ListInstalledReleases { back: mpsc::Sender<Vec<String>> },
    RecordInstallation { back: mpsc::Sender<()>, release_id: String, package_id: String, version: String, install_dir: String },
}

#[derive(Clone)]
pub struct DbActor {
    tx: mpsc::Sender<DbCmd>,
}

impl DbActor {
    pub fn open(path: &str) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<DbCmd>();
        let url = format!("sqlite://{}?mode=rwc", path.replace('\\', "/"));
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
            let rt = match rt { Ok(r) => r, Err(_) => return };
            rt.block_on(async move {
                let pool = match hermit_db::connect(&url).await {
                    Ok(p) => p,
                    Err(_) => return,
                };
                if hermit_db::run_migrations(&pool).await.is_err() {
                    return;
                }
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        DbCmd::GetSetting(k, back) => {
                            let v = hermit_db::get_setting(&pool, &k).await.ok().flatten();
                            let _ = back.send(v);
                        }
                        DbCmd::SetSetting(k, v, back) => {
                            let _ = hermit_db::set_setting(&pool, &k, &v).await;
                            let _ = back.send(());
                        }
                        DbCmd::ListConflicts(back) => {
                            let rows = hermit_db::conflicts::list_conflicts(&pool).await.unwrap_or_default();
                            let mapped = rows
                                .into_iter()
                                .map(|c| ConflictRow {
                                    id: c.id,
                                    entity: c.entity,
                                    entity_id: c.entity_id,
                                    payload: c.payload,
                                    created_at: c.created_at,
                                })
                                .collect();
                            let _ = back.send(mapped);
                        }
                        DbCmd::DeleteConflict(id, back) => {
                            let _ = hermit_db::conflicts::delete_conflict(&pool, id).await;
                            let _ = back.send(());
                        }
                        DbCmd::EnqueueChange { back, entity, entity_id, op, payload, version, updated_at, force } => {
                            let _ = hermit_sync::enqueue(&pool, &entity, &entity_id, &op, Some(&payload), version, &updated_at, force).await;
                            let _ = back.send(());
                        }
                        DbCmd::Resync => {
                            let _ = hermit_sync::request_resync(&pool).await;
                        }
                        DbCmd::ListProfiles(back) => {
                            let rows = hermit_db::profiles::list_profiles(&pool).await.unwrap_or_default();
                            let _ = back.send(rows);
                        }
                        DbCmd::AddProfile { back, name, system, os, exe, args_template, rom_extensions, launch_mode } => {
                            // 目录中心 C2b：建档 + outbox 入队（os 取本机平台，命令内的 os 字段仅保留兼容）
                            let _ = os;
                            let id = hermit_sync::push::push_profile_create(&pool, &name, &system, &exe, &args_template, &rom_extensions, &launch_mode)
                                .await
                                .unwrap_or_default();
                            let _ = back.send(id);
                        }
                        DbCmd::AddProfileFull { back, name, system, exe, args_template, rom_extensions, launch_mode } => {
                            let id = hermit_sync::push::push_profile_create(&pool, &name, &system, &exe, &args_template, &rom_extensions, &launch_mode)
                                .await
                                .unwrap_or_default();
                            let _ = back.send(id);
                        }
                        DbCmd::UpdateProfile { back, id, name, system, exe, args_template, rom_extensions } => {
                            // 目录中心 C2b：编辑 + 本地版本自增 + outbox 入队
                            if let Err(e) = hermit_sync::push::push_profile_update(&pool, &id, &name, &system, &exe, &args_template, &rom_extensions).await {
                                eprintln!("[db] push_profile_update: {e}");
                            }
                            let _ = back.send(());
                        }
                        DbCmd::DeleteProfile(id, back) => {
                            // 目录中心 C2b：本地硬删 + outbox 入队
                            if let Err(e) = hermit_sync::push::push_profile_delete(&pool, &id).await {
                                eprintln!("[db] push_profile_delete: {e}");
                            }
                            let _ = back.send(());
                        }
                        DbCmd::GetGameProfile { game_id, back } => {
                            let row = hermit_db::games_ui::get_game_profile(&pool, &game_id).await.ok().flatten();
                            let _ = back.send(row);
                        }
                        DbCmd::EditGameProfile { back, game_id, title, summary, release_date, cover_url, rating } => {
                            let r = hermit_sync::push::push_game_profile(&pool, &game_id, &title, summary.as_deref(), release_date.as_deref(), cover_url.as_deref(), rating).await;
                            let _ = back.send(r);
                        }
                        DbCmd::UploadGame { back, game_id } => {
                            let r = (|| async {
                                let Some(p) = hermit_db::games_ui::get_game_profile(&pool, &game_id).await.ok().flatten() else {
                                    return Err(String::from("本地无此游戏行"));
                                };
                                hermit_sync::push::push_game_profile(&pool, &p.id, &p.title, p.summary.as_deref(), p.release_date.as_deref(), p.cover_url.as_deref(), p.rating).await
                            })()
                            .await;
                            let _ = back.send(r);
                        }
                        DbCmd::ListInstalledReleases { back } => {
                            let rows: Vec<String> = sqlx::query_as(
                                "SELECT release_id FROM package_installations WHERE active = 1",
                            )
                            .fetch_all(&pool)
                            .await
                            .unwrap_or_default()
                            .into_iter()
                            .map(|(r,): (String,)| r)
                            .collect();
                            let _ = back.send(rows);
                        }
                        DbCmd::RecordInstallation { back, release_id, package_id, version, install_dir } => {
                            // 先将同包旧安装置 inactive（单活跃版本策略）
                            let _ = sqlx::query(
                                "UPDATE package_installations SET active = 0 WHERE package_id = ? AND release_id <> ?",
                            )
                            .bind(&package_id)
                            .bind(&release_id)
                            .execute(&pool)
                            .await;
                            let _ = sqlx::query(
                                "INSERT OR REPLACE INTO package_installations(id, package_id, release_id, version, installed_dir, installed_at, active) VALUES(?, ?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), 1)",
                            )
                            .bind(&uuid::Uuid::new_v4().to_string())
                            .bind(&package_id)
                            .bind(&release_id)
                            .bind(&version)
                            .bind(&install_dir)
                            .execute(&pool)
                            .await;
                            let _ = back.send(());
                        }
                        DbCmd::UploadAllGames { back } => {
                            let r = (|| async {
                                let rows = hermit_db::games_ui::list_uploadable_games(&pool).await.map_err(|e| format!("read: {e}"))?;
                                let mut n = 0usize;
                                for p in &rows {
                                    hermit_sync::push::push_game_profile(&pool, &p.id, &p.title, p.summary.as_deref(), p.release_date.as_deref(), p.cover_url.as_deref(), p.rating).await?;
                                    n += 1;
                                }
                                Ok(n)
                            })()
                            .await;
                            let _ = back.send(r);
                        }
                        DbCmd::Stats(back) => {
                            let st = hermit_db::games_ui::playtime_stats(&pool).await.unwrap_or_default();
                            let _ = back.send(st);
                        }
                        DbCmd::ListSessions { item_id, limit, back } => {
                            let rows = hermit_db::games_ui::sessions_for_item(&pool, &item_id, limit)
                                .await
                                .unwrap_or_default();
                            let _ = back.send(rows);
                        }
                        DbCmd::ListRecentSessions(limit, back) => {
                            let rows = hermit_db::profiles::recent_sessions(&pool, limit).await.unwrap_or_default();
                            let entries: Vec<crate::recent_page::RecentEntry> = rows
                                .into_iter()
                                .map(|r| crate::recent_page::RecentEntry {
                                    title: r.title,
                                    started_at: r.started_at,
                                    duration_secs: r.duration_secs,
                                })
                                .collect();
                            let _ = back.send(entries);
                        }
                        DbCmd::ListTags(back) => {
                            let rows = hermit_db::games_ui::list_tags(&pool).await.unwrap_or_default();
                            let _ = back.send(rows);
                        }
                        DbCmd::TagsForGame(game_id, back) => {
                            let rows = hermit_db::games_ui::tags_for_game(&pool, &game_id).await.unwrap_or_default();
                            let _ = back.send(rows);
                        }
                        DbCmd::SetGameTags { game_id, tag_ids, back } => {
                            // 目录中心 C2b：本地集合写入 + 差量 outbox 入队（game_tags 服务端化）
                            if let Err(e) = hermit_sync::push::push_game_tags_set(&pool, &game_id, &tag_ids).await {
                                eprintln!("[db] push_game_tags_set: {e}");
                            }
                            let _ = back.send(());
                        }
                        DbCmd::UpsertTag { name, color, back } => {
                            let id = hermit_db::games_ui::upsert_tag(&pool, &name, color.as_deref()).await.unwrap_or_default();
                            let _ = back.send(id);
                        }
                        DbCmd::DeleteTag(tag_id, back) => {
                            let _ = hermit_db::games_ui::delete_tag(&pool, &tag_id).await;
                            let _ = back.send(());
                        }
                        DbCmd::RenameTag { id, name, color, back } => {
                            let _ = hermit_db::games_ui::rename_tag(&pool, &id, &name, color.as_deref()).await;
                            let _ = back.send(());
                        }
                        DbCmd::ToggleFavorite(game_id, back) => {
                            let added = hermit_db::games_ui::toggle_favorite(&pool, "local", &game_id).await.unwrap_or(false);
                            let _ = back.send(added);
                        }
                        DbCmd::FindItemByRom(rom_path, back) => {
                            let item = hermit_db::games_ui::find_item_id_by_rom_path(&pool, &rom_path).await.unwrap_or(None);
                            let _ = back.send(item);
                        }
                        DbCmd::GetSourceCounts { back } => {
                            let rows = hermit_db::library::source_game_counts(&pool).await.unwrap_or_default();
                            let _ = back.send(rows);
                        }
                        DbCmd::GetRomPath { item_id, back } => {
                            let p = hermit_db::games_ui::rom_path_for_item(&pool, &item_id).await.ok().flatten();
                            let _ = back.send(p);
                        }
                        DbCmd::StartSession { back, item_id, device_id } => {
                            let id = hermit_db::profiles::start_session(&pool, &item_id, &device_id).await.unwrap_or_default();
                            let _ = back.send(id);
                        }
                        DbCmd::EndSession { back, session_id, duration_secs } => {
                            let _ = hermit_db::profiles::end_session(&pool, &session_id, duration_secs).await;
                            let _ = back.send(());
                        }
                        DbCmd::AddSource { back, kind, name, config } => {
                            let id = hermit_db::library::add_source(&pool, &kind, &name, &config).await.unwrap_or_default();
                            let _ = back.send(id);
                        }
                        DbCmd::ListSources(back) => {
                            let rows = hermit_db::library::list_sources(&pool).await.unwrap_or_default();
                            let _ = back.send(rows);
                        }
                        DbCmd::DeleteSource(id, back) => {
                            let _ = hermit_db::library::delete_source(&pool, &id).await;
                            let _ = back.send(());
                        }
                    }
                }
            });
        });
        Ok(Self { tx })
}


    pub fn get_setting(&self, key: &str) -> Option<String> {
        let (back, rx) = mpsc::channel();
        self.tx.send(DbCmd::GetSetting(String::from(key), back)).ok()?;
        rx.recv().ok().flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::SetSetting(String::from(key), String::from(value), back)).is_ok() {
            let _ = rx.recv();
        }
    }

    pub fn list_conflicts(&self) -> Vec<ConflictRow> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ListConflicts(back)).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    pub fn delete_conflict(&self, id: i64) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::DeleteConflict(id, back)).is_ok() {
            let _ = rx.recv();
        }
    }

    pub fn enqueue_change(&self, entity: &str, entity_id: &str, op: &str, payload: String, version: i64, updated_at: &str, force: bool) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::EnqueueChange {
            back,
            entity: String::from(entity),
            entity_id: String::from(entity_id),
            op: String::from(op),
            payload,
            version,
            updated_at: String::from(updated_at),
            force,
        }).is_ok() {
            let _ = rx.recv();
        }
    }

    /// 单游戏资料（编辑弹窗预填）。
    pub fn get_game_profile(&self, game_id: &str) -> Option<hermit_db::games_ui::GameProfileRow> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::GetGameProfile { game_id: String::from(game_id), back }).is_ok() {
            rx.recv().ok().flatten()
        } else {
            None
        }
    }

    /// 条目 ROM 路径（详情页「打开目录」）。
    pub fn get_rom_path(&self, item_id: &str) -> Option<String> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::GetRomPath { item_id: String::from(item_id), back }).is_ok() {
            rx.recv().ok().flatten()
        } else {
            None
        }
    }

    /// 编辑游戏资料并入同步队列（P4）。
    pub fn edit_game_profile(&self, game_id: &str, title: &str, summary: Option<&str>, release_date: Option<&str>, cover_url: Option<&str>, rating: Option<f64>) -> Result<(), String> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::EditGameProfile { back, game_id: String::from(game_id), title: String::from(title), summary: summary.map(String::from), release_date: release_date.map(String::from), cover_url: cover_url.map(String::from), rating }).is_ok() {
            rx.recv().unwrap_or(Err(String::from("actor 不可达")))
        } else {
            Err(String::from("actor 不可达"))
        }
    }

    /// 单条上传到服务端目录（P3 单条）。
    pub fn upload_game(&self, game_id: &str) -> Result<(), String> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::UploadGame { back, game_id: String::from(game_id) }).is_ok() {
            rx.recv().unwrap_or(Err(String::from("actor 不可达")))
        } else {
            Err(String::from("actor 不可达"))
        }
    }

    /// 批量上传全部库内条目到服务端目录（P3 多选/批量），返回上传数。
    pub fn upload_all_games(&self) -> Result<usize, String> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::UploadAllGames { back }).is_ok() {
            rx.recv().unwrap_or(Err(String::from("actor 不可达")))
        } else {
            Err(String::from("actor 不可达"))
        }
    }

    /// 已安装 release id 列表（active）。
    pub fn list_installed_releases(&self) -> Vec<String> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ListInstalledReleases { back }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// 记录包安装（active=1，同包旧版本置 inactive）。
    pub fn record_installation(&self, release_id: &str, package_id: &str, version: &str, install_dir: &str) {
        let (back, rx) = mpsc::channel();
        let _ = self.tx.send(DbCmd::RecordInstallation {
            back,
            release_id: String::from(release_id),
            package_id: String::from(package_id),
            version: String::from(version),
            install_dir: String::from(install_dir),
        });
        let _ = rx.recv();
    }

    /// 模拟器模板建档（C3c）：显式 launch_mode。
    pub fn add_profile_full(&self, name: &str, system: &str, exe: &str, args_template: &str, rom_extensions: &str, launch_mode: &str) -> String {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::AddProfileFull {
            back,
            name: String::from(name),
            system: String::from(system),
            exe: String::from(exe),
            args_template: String::from(args_template),
            rom_extensions: String::from(rom_extensions),
            launch_mode: String::from(launch_mode),
        }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            String::new()
        }
    }

    pub fn resync(&self) {
        let _ = self.tx.send(DbCmd::Resync);
    }


    pub fn add_source(&self, kind: &str, name: &str, config: &str) -> String {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::AddSource { back, kind: String::from(kind), name: String::from(name), config: String::from(config) }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            String::new()
        }
    }

    /// 各来源条目数（来源管理列表显示）。
    pub fn get_source_counts(&self) -> Vec<(String, i64)> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::GetSourceCounts { back }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    pub fn list_sources(&self) -> Vec<hermit_db::library::SourceRow> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ListSources(back)).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// 重命名/着色标签。
    pub fn rename_tag(&self, id: &str, name: &str, color: Option<&str>) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::RenameTag { id: String::from(id), name: String::from(name), color: color.map(String::from), back }).is_ok() {
            let _ = rx.recv();
            let payload = format!("{{\"id\":\"{}\",\"name\":\"{}\",\"color\":\"{}\"}}", json_esc(id), json_esc(name), json_esc(color.unwrap_or("")));
            self.enqueue_change("tags", id, "upsert", payload, 1, &now_millis(), false);
        }
    }

    pub fn delete_source(&self, id: &str) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::DeleteSource(String::from(id), back)).is_ok() {
            let _ = rx.recv();
        }
    }

    pub fn list_profiles(&self) -> Vec<hermit_db::profiles::ProfileRow> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ListProfiles(back)).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// F3 首页：最近游玩会话（E9-T05，倒序限量）。
    pub fn list_recent_sessions(&self, limit: i64) -> Vec<crate::recent_page::RecentEntry> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ListRecentSessions(limit, back)).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    pub fn add_profile(&self, name: &str, system: &str, exe: &str, args_template: &str, rom_extensions: &str) -> String {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::AddProfile {
            back,
            name: String::from(name),
            system: String::from(system),
            os: String::from("windows"),
            exe: String::from(exe),
            args_template: String::from(args_template),
            rom_extensions: String::from(rom_extensions),
            launch_mode: String::from("direct"),
        }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            String::new()
        }
    }

    pub fn update_profile(&self, id: &str, name: &str, system: &str, exe: &str, args_template: &str, rom_extensions: &str) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::UpdateProfile {
            back,
            id: String::from(id),
            name: String::from(name),
            system: String::from(system),
            exe: String::from(exe),
            args_template: String::from(args_template),
            rom_extensions: String::from(rom_extensions),
        }).is_ok() {
            let _ = rx.recv();
        }
    }

    pub fn delete_profile(&self, id: &str) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::DeleteProfile(String::from(id), back)).is_ok() {
            let _ = rx.recv();
        }
    }


    pub fn playtime_stats(&self) -> hermit_db::games_ui::PlaytimeStats {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::Stats(back)).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            hermit_db::games_ui::PlaytimeStats::default()
        }
    }


    /// 单条目会话历史（E9-T03 详情页）：倒序、限量。
    pub fn list_sessions(&self, item_id: &str, limit: i64) -> Vec<hermit_db::games_ui::SessionRow> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ListSessions { item_id: String::from(item_id), limit, back }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// 标签（T-E9-04）：全量列表。
    pub fn list_tags(&self) -> Vec<hermit_db::games_ui::TagRow> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ListTags(back)).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// 单游戏标签。
    pub fn tags_for_game(&self, game_id: &str) -> Vec<hermit_db::games_ui::TagRow> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::TagsForGame(String::from(game_id), back)).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// 设置单游戏标签集合（空 = 清空）。
    pub fn set_game_tags(&self, game_id: &str, tag_ids: &[String]) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::SetGameTags { game_id: String::from(game_id), tag_ids: tag_ids.to_vec(), back }).is_ok() {
            let _ = rx.recv();
        }
    }

    /// 新建/复用标签，返回 id。
    pub fn upsert_tag(&self, name: &str, color: Option<&str>) -> String {
        let (back, rx) = mpsc::channel();
        let id = if self.tx.send(DbCmd::UpsertTag { name: String::from(name), color: color.map(String::from), back }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            String::new()
        };
        if !id.is_empty() {
            let payload = format!("{{\"id\":\"{}\",\"name\":\"{}\",\"color\":\"{}\"}}", json_esc(&id), json_esc(name), json_esc(color.unwrap_or("")));
            self.enqueue_change("tags", &id, "upsert", payload, 1, &now_millis(), false);
        }
        id
    }

    /// 软删标签并清理关联。
    pub fn delete_tag(&self, tag_id: &str) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::DeleteTag(String::from(tag_id), back)).is_ok() {
            let _ = rx.recv();
            self.enqueue_change("tags", tag_id, "delete", String::from("{}"), 1, &now_millis(), false);
        }
    }
    pub fn toggle_favorite(&self, game_id: &str) -> bool {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::ToggleFavorite(String::from(game_id), back)).is_ok() {
            rx.recv().unwrap_or(false)
        } else {
            false
        }
    }

    pub fn find_item_by_rom(&self, rom_path: &str) -> Option<String> {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::FindItemByRom(String::from(rom_path), back)).is_ok() {
            rx.recv().unwrap_or(None)
        } else {
            None
        }
    }

    pub fn start_session(&self, item_id: &str) -> String {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::StartSession { back, item_id: String::from(item_id), device_id: String::from("self") }).is_ok() {
            rx.recv().unwrap_or_default()
        } else {
            String::new()
        }
    }

    pub fn end_session(&self, session_id: &str, duration_secs: i64) {
        let (back, rx) = mpsc::channel();
        if self.tx.send(DbCmd::EndSession { back, session_id: String::from(session_id), duration_secs }).is_ok() {
            let _ = rx.recv();
        }
    }
}

/// sync_outbox updated_at 口径（与 main.rs hermit_now 一致：epoch millis 字符串）。
fn now_millis() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{now}")
}

/// JSON 字符串转义（标签名/颜色为用户输入，入 sync payload 前必须转义）。
fn json_esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}