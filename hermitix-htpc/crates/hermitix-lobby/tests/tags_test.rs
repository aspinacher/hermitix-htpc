//! 标签数据层测试（T-E9-04）。
use hermitix_lobby::db::games_ui::*;
use hermitix_lobby::db::run_migrations;

async fn setup(tag: &str) -> (sqlx::SqlitePool, std::path::PathBuf) {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-tags-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!(
        "sqlite://{}/t.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/")
    );
    let pool = hermitix_lobby::db::connect(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();
    (pool, dir)
}

#[tokio::test]
async fn upsert_reuses_same_name() {
    let (pool, dir) = setup("upsert").await;
    let id1 = upsert_tag(&pool, "通关", Some("#ff0000")).await.unwrap();
    let id2 = upsert_tag(&pool, "通关", Some("#00ff00")).await.unwrap();
    assert_eq!(id1, id2, "同名标签复用同一 id");
    let rows = list_tags(&pool).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].color.as_deref(),
        Some("#00ff00"),
        "颜色随 upsert 更新"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn set_game_tags_replaces_and_clears() {
    let (pool, dir) = setup("set").await;
    let a = upsert_tag(&pool, "动作", None).await.unwrap();
    let b = upsert_tag(&pool, "双人", None).await.unwrap();
    let c = upsert_tag(&pool, "RPG", None).await.unwrap();

    set_game_tags(&pool, "g1", &[a.clone(), b.clone()])
        .await
        .unwrap();
    let rows = tags_for_game(&pool, "g1").await.unwrap();
    assert_eq!(rows.len(), 2);
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert!(
        names.contains(&"动作") && names.contains(&"双人"),
        "两标签均已关联: {names:?}"
    );
    // 重新赋值：替换（b 移除，c 加入）
    set_game_tags(&pool, "g1", &[a.clone(), c.clone()])
        .await
        .unwrap();
    let rows2 = tags_for_game(&pool, "g1").await.unwrap();
    assert_eq!(rows2.len(), 2);
    assert!(rows2.iter().all(|r| r.name != "双人"), "旧关联被清除");
    // 清空
    set_game_tags(&pool, "g1", &[]).await.unwrap();
    assert!(tags_for_game(&pool, "g1").await.unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn delete_tag_cascades_association() {
    let (pool, dir) = setup("delete").await;
    let a = upsert_tag(&pool, "通关", None).await.unwrap();
    let b = upsert_tag(&pool, "收藏中", None).await.unwrap();
    set_game_tags(&pool, "g1", &[a.clone(), b.clone()])
        .await
        .unwrap();

    delete_tag(&pool, &a).await.unwrap();
    let rows = tags_for_game(&pool, "g1").await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "收藏中");
    let all = list_tags(&pool).await.unwrap();
    assert_eq!(all.len(), 1, "软删标签不进列表");
    let _ = std::fs::remove_dir_all(&dir);
}
