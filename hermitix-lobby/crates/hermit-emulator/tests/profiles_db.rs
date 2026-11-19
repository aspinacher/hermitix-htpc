//! 档案与游玩记录测试（T-E6-01/04）。
use hermit_db::profiles::*;

#[tokio::test]
async fn profile_crud_and_sessions() {
    let dir = std::env::temp_dir().join(format!("hermit-emu-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let url = format!("sqlite://{}/profiles.db?mode=rwc", dir.to_string_lossy().replace('\\', "/"));
    let pool = hermit_db::connect(&url).await.unwrap();
    hermit_db::run_migrations(&pool).await.unwrap();

    // 增
    let id = add_profile(&pool, "RetroArch", "多系统", "windows", "C:\\RA\\retroarch.exe", "{rom}", "nes;sfc", "direct").await.unwrap();
    // 查
    let rows = list_profiles(&pool).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "RetroArch");
    // 改
    update_profile(&pool, &id, "RetroArch2", "多系统", "C:\\RA\\retroarch2.exe", "{rom}", "nes").await.unwrap();
    let rows = list_profiles(&pool).await.unwrap();
    assert_eq!(rows[0].executable_path.as_deref(), Some("C:\\RA\\retroarch2.exe"));
    // 游玩会话
    let sid = start_session(&pool, "item-1", "dev-1").await.unwrap();
    end_session(&pool, &sid, 1800).await.unwrap();
    let recent = recent_sessions(&pool, 5).await.unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].duration_secs, 1800);
    // 删
    delete_profile(&pool, &id).await.unwrap();
    assert_eq!(list_profiles(&pool).await.unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}
