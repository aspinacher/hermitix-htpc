//! TokenStore：轮换式令牌持有与 401 单飞刷新的快照源（04 §3.1 令牌语义 / §6.2）。
//!
//! 铁律：
//! - access=JWT HS256 TTL 30min；refresh=随机 UUID TTL 14 天；remember 30 天；
//!   **轮换式 refresh：旧 refresh 即时失效**（AuthServiceImpl:266-296）。
//! - 续期失败：清 access/refresh、**保留 remember**（可走 login_remember 自动登录）。
//! - 预刷新：`expires_at` 前 5 分钟由 Heartbeat/Auth 队列主动刷新一次（仅优化，
//!   失败不登出，以 401 兜底）。
//! - 持久化落盘（profiles/<p>/tokens.json 0600）由 hermitix-settings 负责，
//!   本模块只管进程内快照与读写互斥。

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

/// 令牌快照（每次刷新整体替换；RwLock 读多写少）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember: Option<String>,
    /// access 过期时刻（RFC3339；登录响应 expires_in 换算）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
}

/// 登录/刷新响应中的用户体（§3.1 tokenPayload.user）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserInfo {
    #[serde(rename = "userId")]
    pub user_id: String,
    pub username: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub roles: Vec<String>,
}

/// 进程内令牌存储（`Arc` 共享给 ApiClient 与各域门面）。
pub struct TokenStore {
    inner: RwLock<TokenSnapshot>,
    user: RwLock<Option<UserInfo>>,
}

impl TokenStore {
    pub fn new() -> Self {
        TokenStore {
            inner: RwLock::new(TokenSnapshot::default()),
            user: RwLock::new(None),
        }
    }

    /// 从落盘快照恢复（启动装配由上层调用；0600 文件读权限校验在外层）。
    pub fn from_snapshot(snapshot: TokenSnapshot, user: Option<UserInfo>) -> Arc<Self> {
        Arc::new(TokenStore {
            inner: RwLock::new(snapshot),
            user: RwLock::new(user),
        })
    }

    pub async fn snapshot(&self) -> TokenSnapshot {
        self.inner.read().await.clone()
    }

    pub async fn user(&self) -> Option<UserInfo> {
        self.user.read().await.clone()
    }

    /// 登录/pair bound/refresh 成功回填（整体替换=轮换语义）。
    pub async fn apply(
        &self,
        access: String,
        refresh: Option<String>,
        expires_in: i64,
        user: Option<UserInfo>,
    ) {
        let expires_at = Utc::now() + Duration::seconds(expires_in);
        let mut w = self.inner.write().await;
        w.access = Some(access);
        if refresh.is_some() {
            w.refresh = refresh;
        }
        w.expires_at = Some(expires_at);
        if let Some(u) = user {
            *self.user.write().await = Some(u);
        }
    }

    /// remember 登录回填（TTL 30 天口径由服务端声明，此处只落 remember 串）。
    pub async fn set_remember(&self, remember: Option<String>) {
        self.inner.write().await.remember = remember;
    }

    /// 续期失败路径：清 access/refresh，保留 remember（04 §6.2）。
    pub async fn clear_session_keep_remember(&self) {
        let mut w = self.inner.write().await;
        w.access = None;
        w.refresh = None;
        w.expires_at = None;
    }

    /// 登出：全清（含 remember）。
    pub async fn clear_all(&self) {
        *self.inner.write().await = TokenSnapshot::default();
        *self.user.write().await = None;
    }

    /// 距过期 ≤ within 即需要刷新（预刷新 5 分钟口径，§6.2）。
    pub async fn needs_refresh(&self, within: Duration) -> bool {
        let snap = self.inner.read().await;
        match (&snap.access, snap.expires_at) {
            (Some(_), Some(exp)) => exp - Utc::now() <= within,
            (None, _) => true, // 无 access：任何刷新尝试都应触发（由调用方判 refresh 存在性）
            (Some(_), None) => true, // 无过期信息：保守触发
        }
    }

    /// 快照是否与当前不同（401 单飞双重检查：他人已续期→直接放行，§6.2）。
    pub async fn access_changed_since(&self, previous: &TokenSnapshot) -> bool {
        let now = self.inner.read().await;
        now.access != previous.access
    }
}

impl Default for TokenStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn apply_and_snapshot_roundtrip() {
        let store = TokenStore::new();
        store
            .apply(
                "jwt-1".into(),
                Some("r-1".into()),
                1800,
                Some(UserInfo {
                    user_id: "u_1".into(),
                    username: "dad".into(),
                    ..Default::default()
                }),
            )
            .await;
        let snap = store.snapshot().await;
        assert_eq!(snap.access.as_deref(), Some("jwt-1"));
        assert_eq!(snap.refresh.as_deref(), Some("r-1"));
        assert!(snap.expires_at.is_some());
        let user = store.user().await.unwrap();
        assert_eq!(user.username, "dad");
    }

    #[tokio::test]
    async fn rotation_replaces_refresh() {
        let store = TokenStore::new();
        store
            .apply("a1".into(), Some("r1".into()), 1800, None)
            .await;
        store
            .apply("a2".into(), Some("r2".into()), 1800, None)
            .await;
        let snap = store.snapshot().await;
        assert_eq!(snap.access.as_deref(), Some("a2"));
        assert_eq!(snap.refresh.as_deref(), Some("r2"));
    }

    #[tokio::test]
    async fn clear_session_keeps_remember() {
        let store = TokenStore::new();
        store
            .apply("a1".into(), Some("r1".into()), 1800, None)
            .await;
        store.set_remember(Some("sel:val".into())).await;
        store.clear_session_keep_remember().await;
        let snap = store.snapshot().await;
        assert!(snap.access.is_none() && snap.refresh.is_none());
        assert_eq!(snap.remember.as_deref(), Some("sel:val"));
    }

    #[tokio::test]
    async fn needs_refresh_window() {
        let store = TokenStore::new();
        // 无 access → 需要
        assert!(store.needs_refresh(Duration::minutes(5)).await);
        store.apply("a".into(), Some("r".into()), 1800, None).await;
        // 刚签发、5 分钟窗口 → 不需要
        assert!(!store.needs_refresh(Duration::minutes(5)).await);
        // 已过期 10s → 需要
        {
            let mut w = store.inner.write().await;
            w.expires_at = Some(Utc::now() - Duration::seconds(10));
        }
        assert!(store.needs_refresh(Duration::minutes(5)).await);
    }

    #[tokio::test]
    async fn change_detection_for_single_flight() {
        let store = TokenStore::new();
        let before = store.snapshot().await;
        assert!(!store.access_changed_since(&before).await);
        store
            .apply("a-new".into(), Some("r".into()), 1800, None)
            .await;
        assert!(store.access_changed_since(&before).await);
    }
}
