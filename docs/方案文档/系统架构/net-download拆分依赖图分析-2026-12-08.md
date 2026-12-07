# net/download 拆分依赖图分析（规则 22 主代码拆分前置）

> 2026-12-08 扫描实证。1401 行 → 五卷方案（0-based 边界）。

## 一、依赖群划分（0-based 行边界）

| 群 | 范围 | 内容 | 内部依赖 | 对外依赖 |
|---|---|---|---|---|
| types | 41-266 | 常量群(42-50)+DownloadId/Priority/Task/State/Progress/PartMeta+自由函数(part_path/meta_path/to_hex/needs_renew/parse_content_range/safe_url_for_log/kbps) | 自包含 | uuid/serde/path |
| ratelimit | 267-436 | Pool/Buckets/TokenBucket（速率控制子系统） | types(DownloadPriority) | std |
| engine | 436-712 | OrphanPart/AttemptOutcome/TaskEntry/TaskTable/DownloadEngine struct+管理 impl（new/submit/pause/resume/cancel/status/recover_scan/recover_purge） | ops(run_task/attempt)+ratelimit+types | sqlx/tokio |
| ops | 712-1191 | 第二 impl 块：run_task/attempt（260 行大方法）+辅助（task_fields/flags/touch_progress/consume_retry/is_terminal/cleanup_part） | types+ratelimit+engine(TaskEntry/TaskTable 字段) | sqlx/tokio/reqwest |
| tests | 1191-1401 | mod tests（210 行，剥壳） | use super::* | - |

## 二、可见性预置修（lobby/media 验证过的修法）

- types 全类型/字段 pub；ratelimit 全类型/方法 pub；engine 与 ops 的 TaskEntry/TaskTable 字段 pub；
- mod.rs re-export：DownloadEngine/DownloadTask/DownloadState/DownloadProgress/DownloadId/DownloadPriority/TokenBucket + 常量 pub(crate)；
- tests.rs 剥壳（mod tests 外壳去+缩进-4）+ use super::{engine::*, ops::*, ratelimit::*, types::*}。

## 三、判据

- cargo test -p hermitix-net 全过；clippy 0；fmt 0；各卷 ≤800（types ~226/ratelimit ~170/engine ~277/ops ~480/mod ~40）。