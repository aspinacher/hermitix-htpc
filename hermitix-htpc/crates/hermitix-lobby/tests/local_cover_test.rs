//! 本地封面探测测试（ROM 同名图片约定）。
use hermitix_lobby::db::games_ui::*;
use hermitix_lobby::db::run_migrations;

#[test]
fn candidates_priority_and_detection() {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-lc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rom = dir.join("Contra.nes");
    std::fs::write(&rom, b"rom").unwrap();

    // 无图片 → None；候选 4 项且顺序正确
    assert!(local_cover_for_rom(rom.to_str().unwrap()).is_none());
    let cands = local_cover_candidates(rom.to_str().unwrap());
    assert_eq!(cands.len(), 4);
    assert!(cands[0].ends_with("Contra.png"));
    assert!(cands[1].ends_with("Contra.jpg"));
    assert!(cands[2].ends_with("folder.jpg"));

    // 仅 folder.jpg → 命中第三优先
    std::fs::write(dir.join("folder.jpg"), b"x").unwrap();
    let hit = local_cover_for_rom(rom.to_str().unwrap()).unwrap();
    assert!(hit.ends_with("folder.jpg"));

    // stem.png 存在 → 优先于 folder
    std::fs::write(dir.join("Contra.png"), b"x").unwrap();
    let hit2 = local_cover_for_rom(rom.to_str().unwrap()).unwrap();
    assert!(hit2.ends_with("Contra.png"), "同名图应最优先");

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rom_path_lookup() {
    let dir = hermitix_core::tmp::dir().join(format!("hermit-lc2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!(
        "sqlite://{}/lc.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/")
    );
    let pool = hermitix_lobby::db::connect(&url).await.unwrap();
    run_migrations(&pool).await.unwrap();

    sqlx::query("INSERT INTO library_sources(id, device_id, kind, display_name, config, created_at) VALUES('s1','d1','rom_directory','D','{}','2026-01-01')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO library_items(id, source_id, external_id, title, installed, last_seen_at, version, updated_at) VALUES('i1','s1','contra','Contra',1,'2026-01-01',1,'2026-01-01')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO rom_files(id, item_id, uri, path, format, size, mtime, hash) VALUES('r1','i1','file:///x/Contra.nes','D:/roms/Contra.nes','nes',100,'2026-01-01',NULL)")
        .execute(&pool).await.unwrap();

    let p = rom_path_for_item(&pool, "i1").await.unwrap();
    assert_eq!(p.as_deref(), Some("D:/roms/Contra.nes"));
    assert!(rom_path_for_item(&pool, "nope").await.unwrap().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
