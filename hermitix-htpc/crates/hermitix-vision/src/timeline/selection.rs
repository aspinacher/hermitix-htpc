// vision timeline photo selection (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// VIS-23 多选批量「批量选择集」（按加入序去重保序；UI 多选态载体）。
/// 批量动作（相册成员增删/分类打标）由 albums/categories 模块公开函数经服务端点组合
/// 实现——本类型只做选择态与本地预检，**禁自造批量端点**（盘点 45 路由无批量端点）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhotoSelection {
    ids: Vec<String>,
}

impl PhotoSelection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.ids.iter().any(|i| i == id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }

    /// 加入（幂等去重；已在集内不重复入列，保加入序）。
    pub fn add(&mut self, id: &str) {
        if !self.contains(id) {
            self.ids.push(id.to_string());
        }
    }

    /// 移除（不存在即无操作）。
    pub fn remove(&mut self, id: &str) {
        self.ids.retain(|i| i != id);
    }

    /// 切换（UI 多选条目点击）。
    pub fn toggle(&mut self, id: &str) {
        if self.contains(id) {
            self.remove(id);
        } else {
            self.add(id);
        }
    }
}

/// 本地预检：剔除本地缓存中不存在/已软删的 id（防批量动作向服务端推幽灵 id）。
/// 冷缓存（本地照片整表空）无法核验 → 原样放行，由服务端 404/400 收敛。
pub async fn verify_existing(
    pool: &SqlitePool,
    selection: &PhotoSelection,
) -> Result<PhotoSelection, VisionError> {
    let warm = !db::photos::list_taken_dates(pool)
        .await
        .map_err(db_err)?
        .is_empty();
    if !warm {
        return Ok(selection.clone());
    }
    let mut kept = PhotoSelection::new();
    for id in selection.ids() {
        if let Some(row) = db::photos::get_photo(pool, id).await.map_err(db_err)? {
            if !row.deleted {
                kept.add(id);
            }
        }
    }
    Ok(kept)
}
