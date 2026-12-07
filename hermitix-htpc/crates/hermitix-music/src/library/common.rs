// music library common (rule-22 split)
#[allow(unused_imports)]
use crate::client::{MusicClient, MusicError};
#[allow(unused_imports)]
use crate::db::{
    albums::{self, AlbumRow},
    artists::{self, ArtistRow},
    favorites::{self, FavoriteRow},
    local::{self, ScanRun, ScanStateRow},
    tracks::{self, TrackRow},
};
#[allow(unused_imports)]
use hermitix_net::{Queue, UserInfo};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// db 错误 → MusicError（DB 层失败归一 Internal，透传原文供排障；learn/vision 同口径）。
pub fn db_err(e: sqlx::Error) -> MusicError {
    MusicError::Internal(format!("music db: {e}"))
}

/// 当前登录用户 id（TokenStore 快照=user_id 来源；未登录 → Validation，不透出网络细节）。
pub async fn current_user_id(client: &MusicClient) -> Result<String, MusicError> {
    client
        .tokens()
        .user()
        .await
        .map(|u: UserInfo| u.user_id)
        .ok_or_else(|| MusicError::Validation(String::from("未登录，无法确定用户")))
}

/// 路径 id 本地前置校验（空白 id 服务端 400，盘点 §3；客户端先行收敛省一次必败往返）。
pub fn validate_id(id: &str, what: &str) -> Result<String, MusicError> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(MusicError::Validation(format!("{what} id 不能为空")));
    }
    Ok(trimmed.to_string())
}

// ====== DTO（wire=camelCase 平铺；业务层自备 serde，client 层不识实体） ======
