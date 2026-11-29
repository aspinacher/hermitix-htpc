//! 双端同步验收（T-E3-08 简化版）：需本地服务端（scripts/dev-server.ps1 start）。
//! 服务端不可达时自动跳过。HTTP/登录经 crate::client::AuthAdapter（B1：禁 reqwest/tungstenite
//! 直依赖，一律经 hermitix-net；AuthAdapter 为 async，直接 block_on 于测试多线程 runtime）。
use hermitix_lobby::client::AuthAdapter;
use hermitix_lobby::db::{connect, run_migrations};
use hermitix_lobby::sync::{enqueue, SyncEngine};
use sqlx::SqlitePool;
use std::time::Duration;

fn server_up(base: &str) -> bool {
    let host = base.replace("http://", "");
    let addr = host.split('/').next().unwrap_or("localhost:80").to_string();
    let mut parts = addr.splitn(2, ':');
    let ip = parts.next().unwrap_or("localhost").to_string();
    let port: u16 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(80);
    std::net::TcpStream::connect((ip.as_str(), port)).is_ok()
}

fn temp_db_url(tag: &str) -> String {
    let dir =
        hermitix_core::tmp::dir().join(format!("hermit-sync-test-{}-{}", tag, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    format!(
        "sqlite://{}/{}.db?mode=rwc",
        dir.to_string_lossy().replace('\\', "/"),
        tag
    )
}

async fn game_exists(pool: &SqlitePool, id: &str, title: &str) -> bool {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT title FROM games WHERE id = ? AND deleted = 0")
            .bind(id)
            .fetch_optional(pool)
            .await
            .unwrap();
    match row {
        Some((t,)) => title.is_empty() || t == title,
        None => false,
    }
}

#[test]
fn dual_device_propagation() {
    let base = std::env::var("HERMIT_SERVER_URL")
        .unwrap_or_else(|_| String::from("http://localhost:8081"));
    if !server_up(&base) {
        eprintln!("server not running; skip dual-device test");
        return;
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    // 注册 + 登录（AuthAdapter async；B1：HTTP 经 hermitix-net ApiClient，禁 blocking 入线程）
    let token = rt.block_on(async {
        let client = AuthAdapter::new(&base).await.expect("client init");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let username = format!("dual-{stamp}");
        let email = format!("{username}@hermit.test");
        let auth = client
            .register(&username, "pass-123456", Some(&email), Some("dual-test"))
            .await
            .expect("register failed");
        auth.token_pair.access_token
    });

    // 先建库迁移，再 spawn 引擎（引擎见 sync_outbox 即跳过迁移；
    // 否则引擎与测试并发跑迁移，0004 rename 会被执行两次而报 no such column）
    rt.block_on(async {
        let pool_a = connect(&temp_db_url("deviceA")).await.unwrap();
        run_migrations(&pool_a).await.unwrap();
        let pool_b = connect(&temp_db_url("deviceB")).await.unwrap();
        run_migrations(&pool_b).await.unwrap();
    });

    // 引擎各自持有连接（在引擎线程内创建），在 block_on 之外 spawn
    let engine_a = SyncEngine::spawn(temp_db_url("deviceA"), base.clone());
    let engine_b = SyncEngine::spawn(temp_db_url("deviceB"), base.clone());
    engine_a.set_token(&token);
    engine_b.set_token(&token);

    rt.block_on(async move {
        let pool_a = connect(&temp_db_url("deviceA")).await.unwrap();
        let pool_b = connect(&temp_db_url("deviceB")).await.unwrap();

        let game_id = uuid::Uuid::new_v4().to_string();
        let payload = format!("{{\"id\":\"{game_id}\",\"title\":\"Contra\",\"normalizedTitle\":\"contra\",\"version\":5}}");
        enqueue(&pool_a, "games", &game_id, "upsert", Some(&payload), 5, "2026-11-14T12:00:00Z", false)
            .await
            .expect("enqueue");
        engine_a.trigger();

        let mut a_seen = false;
        for _ in 0..40 {
            if game_exists(&pool_a, &game_id, "Contra").await {
                a_seen = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert!(a_seen, "device A should see its own synced game");

        let mut b_seen = false;
        for _ in 0..40 {
            if game_exists(&pool_b, &game_id, "Contra").await {
                b_seen = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert!(b_seen, "device B should see device A's game within 8s");

        engine_b.trigger();
        engine_b.trigger();
        tokio::time::sleep(Duration::from_millis(800)).await;
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM games WHERE id = ?")
            .bind(&game_id)
            .fetch_one(&pool_b)
            .await
            .unwrap();
        assert_eq!(count.0, 1, "no duplicate rows after re-sync");

        let payload6 = format!("{{\"id\":\"{game_id}\",\"title\":\"Contra II\",\"normalizedTitle\":\"contra ii\",\"version\":6}}");
        enqueue(&pool_a, "games", &game_id, "upsert", Some(&payload6), 6, "2026-11-14T12:01:00Z", false)
            .await
            .expect("enqueue v6");
        engine_a.trigger();

        let mut b_updated = false;
        for _ in 0..40 {
            if game_exists(&pool_b, &game_id, "Contra II").await {
                b_updated = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert!(b_updated, "device B should see the v6 update");
    });
}
