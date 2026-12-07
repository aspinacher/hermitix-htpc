//! cards（M5-c，LRN-12）：卡片管理业务层（双面编辑/批量导入/搜索/长度前端拦截）。
//!
//! 契约锚（docs/需求文档/领域细分/学习领域/契约盘点.md）：
//! - GET/POST /api/learn/decks/{id}/cards（列表/新增）；PUT/DELETE /api/learn/cards/{id}（编辑/删除）。
//! - **D-LEARN-03 非实体包双形态**同 decks；DELETE 204 无体。
//! - **front ≤1000 / back ≤2000 前端拦截**（盘点 §5.2 实证口径：超限本地拒绝并提示，
//!   不等服务端报错）→ 本模块 validate 前置，LearnError::Validation。
//! - G1 终裁 v1：front/back 纯文本；媒体卡片/公式渲染列 Won't（LRN-23 预留位不回填），
//!   本期不做任何媒体字段。
//! - G3 无分页：卡片列表 cap=200 客户端上限保护（同 decks）。
//! - G7 错题转卡片（Could/M6）：客户端本地生成复用 POST cards 的能力本期预留扩展点，
//!   不做入口；批量导入=本地文本解析（UTF-8，front/back 制表符分隔，失败行按行号定位）。
//!
//! 镜像落地：db::deck 卡片族（upsert_cards/list_cards_by_deck/get_card/tombstone_card/
//! upsert_card_deck_links）。tags_json 禁作过滤键（P4）——写入前 JSON 边界校验已在 db 层，
//! 本模块搜索仅 front/back 本地模糊（镜像库内，2000 卡 ≤1s 口径由索引+预排序承接）。
//! 验收（LRN-12）：front/back 超限拦截；批量导入 500 张失败行定位；搜索阈值达标。
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;

#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::deck::{self, CardRow};
#[allow(unused_imports)]
use crate::decks::{current_user_id, db_err};

pub mod api;
pub mod common;
pub mod import;
pub mod search;
pub mod types;

#[allow(unused_imports)]
pub use api::{create, delete, get, list, refresh, update};
#[allow(unused_imports)]
pub use common::card_from_dto;
#[allow(unused_imports)]
pub use import::{import_cards, parse_import, ImportError, ImportRow};
#[allow(unused_imports)]
pub use search::{escape_like, search};
#[allow(unused_imports)]
pub use types::{
    validate_card_text, CardDto, CardTextBody, CardUpdatedDto, BACK_MAX, FRONT_MAX, LIST_CAP,
};

#[path = "cards/tests.rs"]
#[cfg(test)]
mod tests;
