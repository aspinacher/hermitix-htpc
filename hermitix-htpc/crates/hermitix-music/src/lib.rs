//! hermitix-music（骨架阶段，零依赖；内容归 M1+ 各开发代理，R1/R2 依赖白名单由 xtask conflicts 把关）。
//!
//! 音乐域（S1.5 B9 契约盘点 15 路由 = 在役 14 + MUS-15 歌词 gap 1；Host 信封全 Bearer）：
//! 服务端 music-plugin + S3 = 唯一事实来源，music.db 全表 = 缓存镜像 / 本地优先
//! （2026-11-26 14:26 产品级存储裁决）。差异口径（盘点 §差异明细，客户端侧兜底）：
//! D-MUS-01 读路由无 user_id 过滤 → 缓存表带 user_id 列溯源、共享库呈现兜底（终裁后
//! 只改查询不改表）；D-MUS-02 歌单写路由无属主校验 → 客户端不做越权兜底（服务端 P0
//! 修复后回归）；D-MUS-03 曲目可重复入队且一次删全部 → `music_playlist_tracks` 忠实
//! 镜像、**不建唯一索引**。planned：歌词端点服务端已删（客户端 LRC 内嵌/同目录兜底，
//! `lyrics_cache` 纯本地）、歌单读取/重排端点未曝露（`music_playlist_tracks` 本地累积
//! 态兜底）。契约基线 = docs/需求文档/领域细分/音乐领域/契约盘点.md + 基线快照-v1.json；
//! DDL = 03 卷 §4.3（迁移 0008 逐字）；布局 = docs/方案文档/系统架构/代码目录与文件布局.md §4.3。
//!
//! db（M6-a）：music.db 本地缓存层绿地落地（照 vision M4-a/learn M5-a 同款范式）。
//! 表 = music_track_cache/music_artist_cache/music_album_cache/music_favorites/
//! music_playlists/music_playlist_tracks/music_play_queues/lyrics_cache/
//! music_scan_state 九张 + items 视图（COM-04/COM-11 六列契约定型）+ sync_outbox
//! （§5.1 逐字复用，登记实体 = music_playlist/music_favorite）+ schema_version；
//! 全仓储泛型 sqlx::Executor 兑现 P1 同库同事务。db 层不调网络（契约基线仅约束
//! 表结构承接）；client/业务层（library/player/playlists 三模块）归 M6-b/c。

pub const CRATE_NAME: &str = "hermitix-music";

/// SQLite 池类型再导出（app 桥持有 OnceCell<SqlitePool>；media/vision 同款范式）。
pub use sqlx::SqlitePool;

pub mod client;
pub mod db;
pub mod library;
pub mod player;
pub mod playlists;
