//! 学习桥（批次 RT-11：learn 域 app 组装层；范式镜像 C-1 媒体桥）。
//!
//! 纪律（02 §5/R5）：app 零业务逻辑——网络执行收敛在本桥借用的 tokio runtime
//! （登录桥 worker 池，贯穿 GTK 生命周期）+ hermitix-learn 域函数之上；
//! `hermitix_ui::learn` 只做页面呈现与结果反馈，零网络直连。
//!
//! 会话共享（D-C-01）：每请求从会话槽克隆 `AuthAdapter` 的令牌库
//! （`tokens()`），经 `LearnClient::connect_with_tokens` 构造 learn 客户端——
//! 与登录会话共用同一快照源；net 401 单飞刷新对两个 ApiClient 同源生效
//! （域层 connect_with_tokens 与 RT-11 前序提交同口径）。未配置服务端地址 /
//! 未登录均**显式失败**（禁默认地址兜底、禁 401 空转）。
//!
//! 两级呈现数据流（Refresh/SelectDeck 回合同构）：
//! - `decks::list`（缓存优先读：先本地后服务端刷新；刷新失败=离线可读）回
//!   DeckRow 快照落共享态——SelectDeck 回合的 decks 回传源（UI 选中态保持
//!   语义要求 decks 不能回空）；
//! - `cards::list`（refresh + 双属主过滤读口，RT-7 口径）回 CardRow——
//!   跨属主/换账号 stale 残留一律不可见（服务端 404 语义，不泄存在性）。
//!
//! 本地状态（会话内缓存，非事实源）：`decks` 快照 + `learn.db` 缓存库
//! （每 Profile `cache/learn.db`，服务端 MySQL+S3 为唯一事实源）。
//! card_count 口径：仅对当回合实拉过卡片的卡组给 Some(n)（诚实投影，
//! 未同步卡组 None，UI 回落「计数未同步」）。
//!
//! 复习入口（SM-2）不在本棒范围：UI 页头明示「复习调度随后续批次交付」，
//! 本桥只供 Refresh/SelectDeck 两请求（RT-10 契约两变体，零服务端变更）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use async_channel::Sender;
use tokio::sync::OnceCell;

use hermitix_core::config::ConfigStore;
use hermitix_core::profile::Profile;
use hermitix_learn::client::LearnClient;
use hermitix_learn::db::deck::{CardRow, DeckRow};
use hermitix_learn::db::{self};
use hermitix_learn::{cards, decks, SqlitePool};
use hermitix_ui::learn::{CardItem, DeckItem, LearnEvent, LearnPageContext, LearnRequest};

/// 跨线程共享态（tokio 任务写入/读取；std Mutex 临界区极短且无 await 持锁）。
struct BridgeShared {
    /// 登录桥的 runtime 句柄（spawned 任务由 worker 驱动，不占 GTK 主线程）。
    handle: tokio::runtime::Handle,
    /// 会话槽克隆（每请求快照令牌库）。
    session: crate::session::SessionSlot,
    /// learn.db 每进程一次（按 Profile cache 目录；SQLite 全缓存 carve-out）。
    pool: OnceCell<SqlitePool>,
    cache_dir: PathBuf,
    /// 最近一次成功拉取的卡组行快照（SelectDeck 回合 decks 回传源）。
    decks: Mutex<Vec<DeckRow>>,
}

/// 组装 UI 学习上下文（与 LoginBridge::login_context 同一组装层范式）。
/// 状态经 `Arc<BridgeShared>` 跨 tokio 任务共享（全部 Send）；本模块零 GTK 直连。
pub fn context(
    login_bridge: &crate::session::LoginBridge,
    profile: &Profile,
    store: Rc<RefCell<ConfigStore>>,
) -> LearnPageContext {
    let shared = Arc::new(BridgeShared {
        handle: login_bridge.runtime_handle(),
        session: login_bridge.session_handle(),
        pool: OnceCell::new(),
        cache_dir: profile.dir().join("cache"),
        decks: Mutex::new(Vec::new()),
    });
    LearnPageContext {
        on_request: Some(executor(Arc::clone(&shared), store)),
    }
}

/// 请求执行器（注入 ui/learn.rs）：GTK 线程只做配置快照与通道投递；
/// 网络段落全部 spawn 到 tokio（Send 闭包只持 Arc<BridgeShared>）。
/// 服务端地址取**当前**配置快照（设置页改址即时生效；None=未配置，同步直接
/// 失败反馈——禁默认地址兜底，反硬编码纪律）。
fn executor(
    shared: Arc<BridgeShared>,
    store: Rc<RefCell<ConfigStore>>,
) -> Rc<dyn Fn(LearnRequest, Sender<LearnEvent>) + 'static> {
    Rc::new(move |request: LearnRequest, sender: Sender<LearnEvent>| {
        let Some(server_url) = store.borrow().config().server_url.clone() else {
            let _ = sender.send_blocking(failed("未配置服务端地址（请先在设置页配置）"));
            return;
        };
        let shared = Arc::clone(&shared);
        let handle = shared.handle.clone();
        handle.spawn(async move {
            for event in handle_request(&shared, &server_url, request).await {
                let _ = sender.send(event).await;
            }
        });
    })
}

/// 单请求编排（tokio 上下文）：会话快照 → 客户端构造 → 分支执行。
/// 返回事件序列（恒 1：Loaded 或 Failed——两请求均单终态回合）。
async fn handle_request(
    shared: &BridgeShared,
    server_url: &str,
    request: LearnRequest,
) -> Vec<LearnEvent> {
    let tokens = {
        let guard = shared.session.lock().await;
        guard.as_ref().map(|adapter| adapter.tokens())
    };
    let Some(tokens) = tokens else {
        return vec![failed("未登录（请先登录后加载学习数据）")];
    };
    let client = match LearnClient::connect_with_tokens(server_url, tokens).await {
        Ok(client) => client,
        Err(error) => return vec![failed(&error.user_message())],
    };
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed("learn.db 初始化失败")];
    };
    match request {
        LearnRequest::Refresh => refresh_round(shared, &client, &pool).await,
        LearnRequest::SelectDeck { id } => select_round(shared, &client, &pool, &id).await,
    }
}

/// Refresh 回合：卡组快照刷新 → 落首个卡组卡片 → Loaded。
async fn refresh_round(
    shared: &BridgeShared,
    client: &LearnClient,
    pool: &SqlitePool,
) -> Vec<LearnEvent> {
    let rows = match decks::list(client, pool).await {
        Ok(rows) => rows,
        Err(error) => return vec![failed(&error.user_message())],
    };
    *shared.decks.lock().unwrap() = rows.clone();
    let Some(first) = rows.first() else {
        // 空卡组清单：照出空态（UI 落「尚未加载卡组」+未选卡组提示）。
        return vec![LearnEvent::Loaded {
            decks: Vec::new(),
            cards: Vec::new(),
        }];
    };
    let cards = match cards::list(client, pool, &first.id).await {
        Ok(cards) => cards,
        Err(error) => return vec![failed(&error.user_message())],
    };
    vec![loaded_event(&rows, &cards)]
}

/// SelectDeck 回合：快照在场直接用（跨账号/空快照才重取）→ 该卡组卡片 → Loaded。
async fn select_round(
    shared: &BridgeShared,
    client: &LearnClient,
    pool: &SqlitePool,
    id: &str,
) -> Vec<LearnEvent> {
    let mut rows = shared.decks.lock().unwrap().clone();
    if rows.is_empty() {
        rows = match decks::list(client, pool).await {
            Ok(rows) => rows,
            Err(error) => return vec![failed(&error.user_message())],
        };
        *shared.decks.lock().unwrap() = rows.clone();
    }
    let cards = match cards::list(client, pool, id).await {
        Ok(cards) => cards,
        Err(error) => return vec![failed(&error.user_message())],
    };
    vec![loaded_event(&rows, &cards)]
}

/// learn.db 每进程一次：建 cache 目录 → 直连文件（create_if_missing）→ 迁移。
async fn ensure_pool(shared: &BridgeShared) -> Result<SqlitePool, String> {
    shared
        .pool
        .get_or_try_init(|| async {
            tokio::fs::create_dir_all(&shared.cache_dir)
                .await
                .map_err(|error| format!("创建缓存目录失败：{error}"))?;
            let path = shared.cache_dir.join("learn.db");
            let pool = db::connect_file(&path)
                .await
                .map_err(|error| format!("连接 learn.db 失败：{error}"))?;
            db::run_migrations(&pool)
                .await
                .map_err(|error| format!("learn.db 迁移失败：{error}"))?;
            Ok(pool)
        })
        .await
        .cloned()
}

// —— 纯函数（行 → UI 镜像；单测覆盖）——

/// DeckRow → DeckItem；card_count 仅对当回合实拉过卡片的卡组给 Some(n)
/// （诚实投影：未同步卡组 None，UI 回落「计数未同步」）。
fn deck_item(row: &DeckRow, card_count: Option<i64>) -> DeckItem {
    DeckItem {
        id: row.id.clone(),
        name: row.name.clone(),
        card_count,
    }
}

/// CardRow → CardItem（域类型透传；UI 不本地判属主，只如实呈现回传条目）。
fn card_item(row: &CardRow) -> CardItem {
    CardItem {
        id: row.id.clone(),
        deck_id: row.deck_id.clone(),
        front: row.front.clone(),
        back: row.back.clone(),
        due_at: Some(row.due_at.clone()),
        lapses: Some(row.lapses),
    }
}

/// Loaded 事件装配：按卡片 deck_id 聚合计数（仅命中卡组有数），decks/cards 双清单。
fn loaded_event(decks: &[DeckRow], cards: &[CardRow]) -> LearnEvent {
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for card in cards {
        *counts.entry(card.deck_id.as_str()).or_insert(0) += 1;
    }
    LearnEvent::Loaded {
        decks: decks
            .iter()
            .map(|row| deck_item(row, counts.get(row.id.as_str()).copied()))
            .collect(),
        cards: cards.iter().map(card_item).collect(),
    }
}

fn failed(message: &str) -> LearnEvent {
    LearnEvent::Failed {
        message: message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck_row(id: &str, name: &str) -> DeckRow {
        DeckRow {
            id: id.into(),
            user_id: "u1".into(),
            name: name.into(),
            description: None,
            visibility: "private".into(),
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }
    }

    fn card_row(id: &str, deck_id: &str, front: &str) -> CardRow {
        CardRow {
            id: id.into(),
            deck_id: deck_id.into(),
            user_id: "u1".into(),
            front: front.into(),
            back: "背面".into(),
            tags_json: None,
            lesson_id: None,
            ease: 250,
            interval_days: 0,
            due_at: "2026-12-09T00:00:00.000Z".into(),
            lapses: 1,
            last_grade: None,
            last_reviewed_at: None,
            share_code: None,
            server_rev: 0,
            deleted: false,
            deleted_at: None,
        }
    }

    /// loaded_event：decks 全量回传（UI 选中态保持的前提）+ 仅实拉卡组带计数。
    #[test]
    fn loaded_event_counts_only_fetched_decks() {
        let decks = vec![deck_row("d1", "英语"), deck_row("d2", "日语")];
        let cards = vec![
            card_row("k1", "d1", "abandon"),
            card_row("k2", "d1", "avert"),
            card_row("k3", "d2", "わかる"),
        ];
        let LearnEvent::Loaded {
            decks: items,
            cards: card_items,
        } = loaded_event(&decks, &cards)
        else {
            panic!("Loaded");
        };
        assert_eq!(items.len(), 2, "decks 不得回空（选中态保持语义）");
        assert_eq!(items[0].card_count, Some(2), "实拉卡组带计数");
        assert_eq!(items[1].card_count, Some(1));
        assert_eq!(card_items.len(), 3);
        assert_eq!(card_items[0].front, "abandon");
        assert_eq!(
            card_items[0].due_at.as_deref(),
            Some("2026-12-09T00:00:00.000Z")
        );
        assert_eq!(card_items[0].lapses, Some(1));
    }

    /// 未实拉卡片的卡组：card_count=None（诚实投影，UI 回落「计数未同步」）。
    #[test]
    fn loaded_event_leaves_unsynced_counts_none() {
        let decks = vec![deck_row("d1", "英语"), deck_row("d2", "日语")];
        let cards = vec![card_row("k1", "d1", "abandon")];
        let LearnEvent::Loaded { decks: items, .. } = loaded_event(&decks, &cards) else {
            panic!("Loaded");
        };
        assert_eq!(items[0].card_count, Some(1));
        assert_eq!(items[1].card_count, None, "未实拉卡组禁猜数");
    }

    /// 失败文案透传（Failed 直角进 hint 行，不透网络细节）。
    #[test]
    fn failed_carries_message_verbatim() {
        let LearnEvent::Failed { message } = failed("未登录（请先登录后加载学习数据）")
        else {
            panic!("Failed");
        };
        assert_eq!(message, "未登录（请先登录后加载学习数据）");
    }
}
