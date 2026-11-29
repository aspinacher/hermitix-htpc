//! 游玩时长统计测试（E9 增量）。
use hermitix_lobby::db::games_ui::*;
use hermitix_lobby::db::run_migrations;

#[tokio::test]
async fn stats_aggregate_sessions() {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-stats-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!(
        "sqlite://{}/stats.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/")
    );
    let pool = hermitix_lobby::db::connect(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();

    sqlx::query("INSERT INTO library_sources(id, device_id, kind, display_name, config, created_at) VALUES('s1','d1','rom_directory','D','{}','2026-01-01')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO library_items(id, source_id, external_id, title, version, updated_at) VALUES('i1','s1','contra','Contra','1','2026-01-01')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO library_items(id, source_id, external_id, title, version, updated_at) VALUES('i2','s1','sonic','Sonic','1','2026-01-01')")
        .execute(&pool).await.unwrap();

    // 两天、两款游戏的会话
    sqlx::query("INSERT INTO play_sessions(id, item_id, device_id, started_at, duration_secs) VALUES('p1','i1','d1','2026-11-13T10:00:00Z',1800)")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO play_sessions(id, item_id, device_id, started_at, duration_secs) VALUES('p2','i1','d1','2026-11-14T10:00:00Z',600)")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO play_sessions(id, item_id, device_id, started_at, duration_secs) VALUES('p3','i2','d1','2026-11-14T11:00:00Z',300)")
        .execute(&pool).await.unwrap();

    let st = playtime_stats(&pool).await.unwrap();
    assert_eq!(st.total_games, 2);
    assert_eq!(st.sessions, 3);
    assert_eq!(st.total_secs, 2700);
    assert_eq!(st.top.len(), 2);
    assert_eq!(st.top[0].0, "Contra", "时长最高者排第一");
    assert_eq!(st.top[0].1, 2400);
    assert_eq!(st.recent_days.len(), 2);
    assert_eq!(st.recent_days[0].0, "2026-11-13");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn stats_empty_library_zeroed() {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-stats0-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!(
        "sqlite://{}/stats0.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/")
    );
    let pool = hermitix_lobby::db::connect(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let st = playtime_stats(&pool).await.unwrap();
    assert_eq!(st.total_games, 0);
    assert_eq!(st.total_secs, 0);
    assert_eq!(st.top.len(), 0);
    assert_eq!(st.recent_days.len(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn sessions_for_item_orders_desc_and_filters_item() {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-sess-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!(
        "sqlite://{}/sess.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/")
    );
    let pool = hermitix_lobby::db::connect(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();

    sqlx::query("INSERT INTO library_sources(id, device_id, kind, display_name, config, created_at) VALUES('s1','d1','rom_directory','D','{}','2026-01-01')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO library_items(id, source_id, external_id, title, version, updated_at) VALUES('i1','s1','contra','Contra','1','2026-01-01')")
        .execute(&pool).await.unwrap();

    sqlx::query("INSERT INTO play_sessions(id, item_id, device_id, started_at, duration_secs) VALUES('p1','i1','d1','2026-11-13T10:00:00Z',1800)")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO play_sessions(id, item_id, device_id, started_at, duration_secs) VALUES('p2','i1','d1','2026-11-14T10:00:00Z',600)")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO play_sessions(id, item_id, device_id, started_at, duration_secs) VALUES('pX','i-other','d1','2026-11-14T12:00:00Z',60)")
        .execute(&pool).await.unwrap();

    let rows = sessions_for_item(&pool, "i1", 20).await.unwrap();
    assert_eq!(rows.len(), 2, "仅返回目标条目会话");
    assert_eq!(rows[0].started_at, "2026-11-14T10:00:00Z", "倒序：最新在前");
    assert_eq!(rows[0].duration_secs, 600);
    assert!(rows[0].ended_at.is_none());

    let empty = sessions_for_item(&pool, "i-none", 20).await.unwrap();
    assert!(empty.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
