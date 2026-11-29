//! Steam 本机物化测试（统一库视图）。
use hermitix_lobby::db::games_ui::*;
use hermitix_lobby::db::profiles::{end_session, start_session};
use hermitix_lobby::db::run_migrations;

#[tokio::test]
async fn steam_games_appear_in_library() {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-steamitem-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!(
        "sqlite://{}/steam.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/")
    );
    let pool = hermitix_lobby::db::connect(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();

    let item1 = upsert_steam_game(&pool, "620", "Portal 2").await.unwrap();
    let item2 = upsert_steam_game(&pool, "730", "Counter-Strike 2")
        .await
        .unwrap();
    assert_eq!(item1, "item-steam-620");
    assert_eq!(item2, "item-steam-730");

    // 统一库视图：Steam 游戏立即可见，来源为 steam
    let games = list_games(&pool, Some("steam"), false, 100).await.unwrap();
    assert_eq!(games.len(), 2);
    assert_eq!(games[0].title, "Counter-Strike 2");
    assert_eq!(games[0].source_kind, "steam");
    assert!(games[0].game_id.is_some(), "steam 条目应关联 game_id");

    // 全部来源视图也应包含
    let all = list_games(&pool, None, false, 100).await.unwrap();
    assert_eq!(all.len(), 2);

    // 幂等：重复 upsert 不产生重复条目
    upsert_steam_game(&pool, "620", "Portal 2").await.unwrap();
    let again = list_games(&pool, Some("steam"), false, 100).await.unwrap();
    assert_eq!(again.len(), 2, "重复入库应幂等");

    // 收藏可作用于 steam 条目（game_id 已关联）
    let gid = games
        .iter()
        .find(|g| g.title == "Portal 2")
        .unwrap()
        .game_id
        .clone()
        .unwrap();
    let added = toggle_favorite(&pool, "local", &gid).await.unwrap();
    assert!(added);
    let favs = list_games(&pool, Some("steam"), true, 100).await.unwrap();
    assert_eq!(favs.len(), 1);
    assert_eq!(favs[0].title, "Portal 2");

    // 游玩会话归因到 steam 条目
    let sid = start_session(&pool, "item-steam-620", "self")
        .await
        .unwrap();
    end_session(&pool, &sid, 900).await.unwrap();
    let st = playtime_stats(&pool).await.unwrap();
    assert_eq!(st.sessions, 1);
    assert_eq!(st.total_secs, 900);
    assert_eq!(st.top[0].0, "Portal 2");

    let _ = std::fs::remove_dir_all(&dir);
}
