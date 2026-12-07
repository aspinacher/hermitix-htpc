//! 记忆卡族四表仓储（03 卷 §4.6，迁移 0010）：deck / card / deck_member / card_deck_link。
//! v1 唯一可写面（T-LEARN-05：LMS 13 表只拉不写，本族 + review 链可写、进 outbox）。
//! SM-2 权威位口径（v1.1 终签）：card 的 ease/interval_days/due_at/lapses/last_grade/last_reviewed_at
//! 为**本地计算写入列**（评级即时生效、UI 零等待；重连后服务端 recompute 终态覆盖本地镜像收敛校准）；
//! ease 整型百分值×100（250=2.50，禁 REAL 舍入漂移）；SM-2 状态派生不落库。
//! deck/card 服务端 DELETE 为硬删无回收站（D-LEARN-03）→ 本地 tombstone 仅 UI 层 30 天兜底，不做可恢复假闭环。
//! D-LEARN-01/02 兜底：list_due/list_due_in_deck 按 idx_card_due 本地全量 due 排序 + 按卡组本地过滤
//! （服务端 limit 50 硬编码、无 deck_id 维度，与服务端分批重拉互补）。
//! tags_json=payload 禁作过滤键（P4），写入前过 JSON 边界校验。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

pub mod card;
pub mod common;
pub mod link;
pub mod member;
pub mod repository;

pub use card::{
    get_card, get_card_visible, list_cards_by_deck, list_due, list_due_in_deck, tombstone_card,
    upsert_cards, CardRow,
};
pub use common::{validate_tags_json, CardBrief};
pub use link::{
    get_card_deck_link, list_links_by_card, list_links_by_lesson, unlink_card_deck_link,
    upsert_card_deck_links, CardDeckLinkRow,
};
pub use member::{
    get_deck_member, list_members_by_deck, list_members_by_share_code, unlink_deck_member,
    upsert_deck_members, DeckMemberRow,
};
pub use repository::{get_deck, list_decks_by_user, tombstone_deck, upsert_decks, DeckRow};

#[path = "deck/tests.rs"]
#[cfg(test)]
mod tests;
