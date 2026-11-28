//! push 线构造（M3-c）：outbox 行 → ChangeWire + wire version 口径。
//!
//! D-MEDIA-SYNC-01：media_mark 无本地版本列、payload 快照无 `updated_at` 字段
//! （生产者 detail.rs 只带 media_id/intro_secs/outro_secs/auto_detected），
//! `wire_version` 实际恒走 client_seq 回落路径——时钟毫秒 LWW 降级口径，
//! 待 04 §1.5 gap 登记（media_mark 服务端未注册，unknown entity 拒收=等待注册）。

use serde_json::Value;

use crate::client::MediaError;
use crate::db::outbox::OutboxEntry;
use crate::sync::ChangeWire;

/// outbox 行 → push 线：op 透传；`payload=None`（delete 墓碑）→ 空对象；
/// `Some(s)` 坏 JSON → `MediaError`（本地 WAL 损坏不静默丢行）。
/// version = `wire_version(payload, client_seq)`（D-MEDIA-SYNC-01）。
pub fn to_wire(entry: &OutboxEntry) -> Result<ChangeWire, MediaError> {
    let payload = match &entry.payload {
        None => Value::Object(Default::default()),
        Some(s) => serde_json::from_str::<Value>(s)
            .map_err(|e| MediaError::Internal(format!("outbox payload 坏 JSON: {e}")))?,
    };
    let version = wire_version(&payload, entry.client_seq);
    Ok(ChangeWire {
        entity: entry.entity_type.clone(),
        entity_id: entry.entity_id.clone(),
        op: entry.op.clone(),
        payload,
        version,
    })
}

/// wire version 口径（D-MEDIA-SYNC-01）：payload.updated_at 存在且可解析
/// （RFC3339）→ epoch 毫秒；缺失/非字符串/解析失败 → 回落 client_seq。
/// media_mark 实际恒走回落路径（见模块头登记）。
pub fn wire_version(payload: &Value, client_seq: i64) -> i64 {
    payload
        .get("updated_at")
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(client_seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(payload: Option<&str>, client_seq: i64) -> OutboxEntry {
        OutboxEntry {
            id: 1,
            entity_type: String::from("media_mark"),
            entity_id: String::from("m1"),
            op: String::from("upsert"),
            payload: payload.map(String::from),
            client_seq,
            base_cursor: None,
            attempts: 0,
        }
    }

    /// upsert 带 payload → wire 字段逐一断言（单数实体 + snake 键原样透传）。
    #[test]
    fn to_wire_upsert_with_payload_fields() {
        let e = entry(
            Some(r#"{"media_id":"m1","intro_secs":90,"outro_secs":180,"auto_detected":false}"#),
            42,
        );
        let c = to_wire(&e).expect("wire");
        assert_eq!(c.entity, "media_mark");
        assert_eq!(c.entity_id, "m1");
        assert_eq!(c.op, "upsert");
        // D-MEDIA-SYNC-01：payload 无 updated_at → 恒回落 client_seq
        assert_eq!(c.version, 42);
        let obj = c.payload.as_object().expect("obj");
        assert_eq!(obj.get("media_id").and_then(|v| v.as_str()), Some("m1"));
        assert_eq!(obj.get("intro_secs").and_then(|v| v.as_i64()), Some(90));
        assert_eq!(obj.get("outro_secs").and_then(|v| v.as_i64()), Some(180));
        assert_eq!(
            obj.get("auto_detected").and_then(|v| v.as_bool()),
            Some(false)
        );
        // 无 updated_at 键（范本口径：push 线不带）
        assert!(!obj.contains_key("updated_at"));
    }

    /// delete 墓碑（payload=None）→ 空对象（非 null，服务端 record 组件要对象）。
    #[test]
    fn to_wire_delete_payload_empty_object() {
        let mut e = entry(None, 7);
        e.op = String::from("delete");
        let c = to_wire(&e).expect("wire");
        assert_eq!(c.op, "delete");
        assert_eq!(c.payload, serde_json::json!({}), "墓碑 payload 恒空对象");
        assert_eq!(c.version, 7);
    }

    /// 坏 JSON payload → MediaError（不静默丢行）。
    #[test]
    fn to_wire_bad_json_errors() {
        let e = entry(Some("{not json"), 1);
        let err = to_wire(&e).expect_err("坏 JSON 应报错");
        assert!(err.to_string().contains("坏 JSON"), "{err}");
    }

    /// version 链三态：RFC3339 updated_at → epoch ms / 缺字段 → client_seq /
    /// 不可解析串 → client_seq。
    #[test]
    fn wire_version_three_states() {
        let with_ts = serde_json::json!({"updated_at": "2026-11-29T00:00:00Z"});
        assert_eq!(wire_version(&with_ts, 5), 1795910400000); // 2026-11-29T00:00:00Z
        let no_field = serde_json::json!({"media_id": "m1"});
        assert_eq!(wire_version(&no_field, 9), 9);
        let bad = serde_json::json!({"updated_at": "not-a-date"});
        assert_eq!(wire_version(&bad, 11), 11);
        let non_str = serde_json::json!({"updated_at": 123});
        assert_eq!(wire_version(&non_str, 13), 13);
    }
}
