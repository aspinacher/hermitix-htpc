// sync shared constants & helpers (rule-22 split)

pub(crate) const DEAD_LETTER_AFTER: i64 = 8;
pub(crate) const CURSOR_ROW: &str = "*";

pub(crate) fn http_err(e: crate::core::HermitError) -> String {
    format!("sync: {e}")
}
