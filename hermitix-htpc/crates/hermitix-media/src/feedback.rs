//! 意见反馈（卷F4:80「关于·诊断」区 → 04 §4.1 `POST /api/feedback`，MEDIA-43）。
//!
//! 契约口径：
//! - body：`{media_id?, message}`（snake_case 读数；`media_id` 可空 = 通用反馈）；
//! - 回包：`{status:"received"}`（服务端**仅 tracing 不落库** → 客户端**禁**承诺「已入库/会被处理」）；
//! - 客户端**先行校验**：`message` 空/全空白 → `Validation`（禁发必失败请求）。

use crate::client::{MediaClient, MediaError};
use hermitix_net::Queue;

/// 反馈请求体（snake_case；`media_id` 可空 = 与具体媒体无关的通用反馈）。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FeedbackBody {
    pub media_id: Option<String>,
    pub message: String,
}

impl FeedbackBody {
    /// 客户端先行校验（正例：非空；反例：空/全空白 → Validation，禁发必失败请求）。
    pub fn validate(&self) -> Result<(), MediaError> {
        if self.message.trim().is_empty() {
            return Err(MediaError::Validation("反馈内容不能为空".to_string()));
        }
        Ok(())
    }
}

/// 反馈回包（服务端仅确认收到；**不落库**）。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FeedbackAck {
    pub status: String,
}

/// 提交意见反馈（`POST /api/feedback`）。
pub async fn post_feedback(
    client: &MediaClient,
    media_id: Option<&str>,
    message: &str,
) -> Result<FeedbackAck, MediaError> {
    let body = FeedbackBody {
        media_id: media_id.map(str::to_string),
        message: message.to_string(),
    };
    body.validate()?;
    client
        .post_json("/api/feedback", &body, Queue::Interactive)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 客户端先行校验：空/全空白反馈**禁发**（反例），非空放行（正例）。
    #[test]
    fn feedback_body_rejects_blank_message() {
        let empty = FeedbackBody {
            media_id: None,
            message: String::new(),
        };
        assert!(matches!(empty.validate(), Err(MediaError::Validation(_))));
        let blank = FeedbackBody {
            media_id: None,
            message: "   \n\t".to_string(),
        };
        assert!(matches!(blank.validate(), Err(MediaError::Validation(_))));
        let ok = FeedbackBody {
            media_id: Some("m-1".to_string()),
            message: "播放器进度条偶发卡顿".to_string(),
        };
        assert!(ok.validate().is_ok());
    }

    /// 契约：请求体键名走 snake_case（服务端按 `media_id`/`message` 读取）。
    #[test]
    fn feedback_body_serializes_snake_case_keys() {
        let body = FeedbackBody {
            media_id: Some("m-1".to_string()),
            message: "hello".to_string(),
        };
        let json = serde_json::to_value(&body).expect("序列化失败");
        assert!(json.get("media_id").is_some(), "应含 media_id 键");
        assert!(json.get("message").is_some(), "应含 message 键");
        assert!(json.get("mediaId").is_none(), "禁 camelCase 键名");
    }
}
