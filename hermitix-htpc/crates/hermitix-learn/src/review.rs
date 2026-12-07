//! review（M5-c，LRN-13/14）：复习调度与会话业务层。详见子模块头注释（rule-22 split）。

pub mod drain;
pub mod session;
pub mod types;

pub use drain::{backoff_delay, drain, DrainReport};
pub use session::{cap_session, post_grade, validate_grade};
pub use types::{
    iso_utc, new_client_uuid_v4, DueQueueDto, GradeAckDto, GradeBody, GradeOutcome, SessionCard,
    SessionQueue, BACKOFF_BASE_MS, BACKOFF_CAP_MS, DRAIN_BATCH, LOCAL_DUE_SCAN, MAX_SLEEP_DEFAULT,
    OUTBOX_MAX_ATTEMPTS, SERVER_DUE_LIMIT, SESSION_CAP,
};

#[path = "review/tests.rs"]
#[cfg(test)]
mod tests;
