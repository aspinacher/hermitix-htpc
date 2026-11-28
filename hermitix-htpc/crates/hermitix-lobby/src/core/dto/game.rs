use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 逻辑游戏：跨来源（Steam / ROM / 模拟器）聚合的唯一目录条目。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GameDto {
    pub id: Uuid,
    pub title: String,
    pub normalized_title: String,
    pub summary: Option<String>,
    pub release_date: Option<NaiveDate>,
    pub cover_url: Option<String>,
    pub rating: Option<f32>,
    pub version: i64,
    pub updated_at: DateTime<Utc>,
}

/// 平台身份：把目录条目锚定到外部体系（steam:620 / scraper:nes:xxx）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GameIdentityDto {
    pub id: Uuid,
    pub game_id: Uuid,
    pub source_type: String,
    pub external_id: String,
    pub confidence: Option<f32>,
    pub version: i64,
    pub updated_at: DateTime<Utc>,
}

/// 库来源类型。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    RomDirectory,
    Steam,
    Playlist,
}

/// 库来源。config 中的本机路径仅存客户端（ADR-002/009），服务端只保存展示信息。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LibrarySourceDto {
    pub id: Uuid,
    pub device_id: Uuid,
    pub kind: SourceKind,
    pub display_name: String,
    pub config: serde_json::Value,
    pub last_scan_at: Option<DateTime<Utc>>,
}

/// 来源内可播放条目。installed 为设备本地视图，同步时按 device_id 隔离。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LibraryItemDto {
    pub id: Uuid,
    pub source_id: Uuid,
    pub game_id: Option<Uuid>,
    pub external_id: String,
    pub title: String,
    pub installed: Option<bool>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub version: i64,
    pub updated_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_roundtrips_through_json() {
        let g = GameDto {
            id: Uuid::nil(),
            title: String::from("Contra"),
            normalized_title: String::from("contra"),
            summary: None,
            release_date: None,
            cover_url: None,
            rating: Some(9.5),
            version: 3,
            updated_at: Utc::now(),
        };
        let json = serde_json::to_string(&g).unwrap();
        let back: GameDto = serde_json::from_str(&json).unwrap();
        assert_eq!(back.title, "Contra");
        assert_eq!(back.version, 3);
    }

    #[test]
    fn source_kind_is_snake_case() {
        assert_eq!(
            serde_json::to_string(&SourceKind::RomDirectory).unwrap(),
            String::from("\"rom_directory\"")
        );
    }
}
