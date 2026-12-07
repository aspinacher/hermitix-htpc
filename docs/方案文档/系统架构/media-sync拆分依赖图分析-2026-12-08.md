# media/sync 拆分依赖图分析（规则 22 主代码拆分前置）

> 上轮失败教训落地：先落依赖图分析文档再执行拆分。2026-12-08 扫描实证（0-based 边界）。

## 一、依赖群划分（0-based 行边界）

| 群 | 范围 | 内容 | 内部依赖 | 对外依赖 |
|---|---|---|---|---|
| wire | 38-141 | derive+ChangeWire/PushReq/PushResp/PullResp/PullEntities/JournalRow/MarkPlan + 常量群（DEAD_LETTER/CURSOR_ENTITY/BATCH_LIMIT/PULL_LIMIT/POLL_INTERVAL） | 自包含 | serde/Duration |
| engine | 141-221 | SyncEngine struct + impl（run_cycle/push_once 等） | 调 pipeline 群、wire 群、常量 | sqlx/tokio/Ordering |
| pipeline | 221-566 | db_err/backoff/reject_reason/is_unknown_entity/should_full_resync/apply_pull/normalize_snapshot/plan_incremental/parse_mark/camel_key/camel_to_snake/singular_of | 群内互调（apply_pull←normalize+plan；parse←MarkPlan）+ 用 wire 类型 | serde_json |
| tests | 566-1432 | mod tests（866 行，豁免先例） | use super::* | - |

## 二、上轮失败根因（修正后）

1. wire 区起点 39 是 derive 行——上轮从 39 切正确，但 **derive 与 struct 之间若被切**（39/40 分离）会炸；
2. engine 区 141..221 的 **impl 尾部可能含跨域调用**（push_once 调 collect_outbox 等）——需确认这些 fn 在 pipeline 群且 pub；
3. mod.rs 重组时 mod 声明清单要核对（catalog/downloader/installer/push 不丢）。

## 三、拆分执行边界（下轮照此执行）

1. wire.rs = 38-141 + use serde::{Deserialize, Serialize}（derive 用全路径也可）
2. engine.rs = 141-221 + use super::{wire types, pipeline fns, 常量} + use sqlx/tokio/Ordering/Arc
3. pipeline.rs = 221-566 + use super::{wire types, 常量} + use crate::client::MediaError + sqlx
4. mod.rs = 头(0-38 doc+mod push) + pub mod wire/pipeline + re-export + 常量 pub(crate) + #[cfg(test)] mod tests;
5. tests.rs = 566-1432 剥壳（mod tests 外壳去、缩进-4）
6. 每块边界用 doc/attr 吸附验证；derive 行与 struct 必须同卷。

## 四、判据

- cargo test -p hermitix-media 147 全过；clippy 0；fmt 0；各卷 ≤800（wire ~104/engine ~81/pipeline ~346/mod ~40）。