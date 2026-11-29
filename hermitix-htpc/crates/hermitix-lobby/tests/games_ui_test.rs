//! 游戏库查询层测试（E9）。
use hermitix_lobby::db::games_ui::*;
use hermitix_lobby::db::run_migrations;

#[tokio::test]
async fn list_games_after_scan() {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-gui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!(
        "sqlite://{}/test.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/")
    );
    let pool = hermitix_lobby::db::connect(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();

    // 插入来源 + 条目
    sqlx::query("INSERT INTO library_sources(id, device_id, kind, display_name, config, created_at) VALUES('src-1','dev-1','rom_directory','Test Dir','{}','2026-01-01')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO library_items(id, source_id, external_id, title, version, updated_at) VALUES('item-1','src-1','contra','Contra','1','2026-01-01')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO library_items(id, source_id, external_id, title, version, updated_at) VALUES('item-2','src-1','sonic','Sonic','1','2026-01-01')")
        .execute(&pool).await.unwrap();

    let games = list_games(&pool, None, false, 100).await.unwrap();
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].title, "Contra");

    // 收藏
    let added = toggle_favorite(&pool, "user-1", "game-1").await.unwrap();
    assert!(added);
    let fav_games = list_games(&pool, None, true, 100).await.unwrap();
    // game_id 是 None（未关联）所以 favorites 不命中 — 这是预期行为
    assert_eq!(fav_games.len(), 0);

    // 总数
    let cnt = game_count(&pool).await.unwrap();
    assert_eq!(cnt, 2);

    let _ = std::fs::remove_dir_all(&dir);
}
