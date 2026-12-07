# lobby/sync/mod.rs 拆分依赖图分析（规则 22 主代码拆分前置）

> 上轮失败教训落地：先用函数级依赖图定边界，再执行拆分。2026-12-08 扫描实证。

## 一、依赖群划分（行号 1-based）

| 群 | 范围 | 内容 | 内部依赖 | 对外依赖 |
|---|---|---|---|---|
| wire | 31-101 | ChangeWire/PushReq/PushResp/PullResp/JournalRow/Cmd | 自包含 | serde |
| engine | 102-443 | SyncEngine struct/WsEventAction/ws_event_action/ws_queue_gauge_line/impl(spawn..trigger)/http_err | impl 调 outbox 群、wire 群 | hermitix-net/sqlx/mpsc |
| outbox | 444-856 | OutboxRow/fetch_push(458)/mark_pushed(534)/backoff_cycles(497)/reject_reason_for(554)/should_full_resync(630) | 群内互调（mark_pushed←backoff；fetch→OutboxRow） | sqlx/serde_json |
| platform | 857-1040 | local_platform/arch_alias/profile_matches_local_platform/tag_pair/camel_key/camel_to_snake/singular_of | 自包含 | serde_json |

## 二、上轮失败根因（修正）

- 行号区间 444-856 实际正确，失败在**边界行含 doc 注释/属性被切**（444 行附近的 fn doc）——
  需用「doc/attr 归属向上吸附」规则（同 fn 拆分纪律）；
- engine 区含 http_err(440-443)但 impl 内 async fn（spawn 等）自包含 ✓。

## 三、拆分执行边界（下轮照此执行）

1. wire.rs = 31-101 + 头（use serde::Deserialize）
2. engine.rs = 102-443（impl 内调 outbox 经 `use super::outbox::*`）
3. outbox.rs = 444-856（doc/attr 吸附：从 443 往上扫到非注释行）
4. platform.rs = 857-1040
5. mod.rs = 头+use+`pub mod wire/engine/outbox/platform;`+re-export+#[cfg(test)] mod tests;（~30 行）
6. 每块边界用**括号深度+doc/attr 吸附**验证后再写盘（禁纯行号）。

## 四、判据

- cargo test -p hermitix-lobby 130 全过；clippy 0；fmt 0；各卷 ≤800。