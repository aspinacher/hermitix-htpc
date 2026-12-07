// learn cards import (rule-22 split)
#[allow(unused_imports)]
use super::api::create;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::deck::{self, CardRow};
#[allow(unused_imports)]
use crate::decks::{current_user_id, db_err};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// 导入解析行（成功行：行号 + 去空白正文）。
#[derive(Debug, Clone, PartialEq)]
pub struct ImportRow {
    pub line: usize,
    pub front: String,
    pub back: String,
}

/// 导入解析失败行（按行号定位：验收「导入 500 张失败行定位」）。
#[derive(Debug, Clone, PartialEq)]
pub struct ImportError {
    pub line: usize,
    pub reason: String,
}

/// 导入文本解析（纯函数：UTF-8，front⇥back 制表符分隔；空行跳过；
/// 失败行按 1 起始行号定位，含超限/空值——单行失败不影响其余行解析）。
pub fn parse_import(text: &str) -> (Vec<ImportRow>, Vec<ImportError>) {
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((front, back)) = trimmed.split_once('\t') else {
            errors.push(ImportError {
                line: line_no,
                reason: String::from("缺少制表符分隔（格式：front ⇥ back）"),
            });
            continue;
        };
        match validate_card_text(front, back) {
            Ok((front, back)) => rows.push(ImportRow {
                line: line_no,
                front,
                back,
            }),
            Err(e) => errors.push(ImportError {
                line: line_no,
                reason: e.to_string(),
            }),
        }
    }
    (rows, errors)
}

/// 批量导入（逐条 POST cards：服务端无批量端点。返回成功张数 + 解析失败行清单。
/// 网络/落库失败为致命错（Err 上抛，不做部分成功假闭环）。
pub async fn import_cards(
    client: &LearnClient,
    pool: &SqlitePool,
    deck_id: &str,
    text: &str,
) -> Result<(usize, Vec<ImportError>), LearnError> {
    let (rows, errors) = parse_import(text);
    let mut created = 0usize;
    for row in &rows {
        create(client, pool, deck_id, &row.front, &row.back).await?;
        created += 1;
    }
    Ok((created, errors))
}
