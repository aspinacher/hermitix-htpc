//! 本地配置（VC-8）：数字键 1-9 ↔ 分类 id 映射，存 %LOCALAPPDATA%/hermitix-vision/config.json。
//! 默认：按分类创建顺序占 1-9（超出 9 的分类无键位）。

use std::collections::HashMap;
use std::path::PathBuf;

fn config_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|_| std::env::var("TEMP").map(PathBuf::from))
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = base.join("hermitix-vision");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("config.json")
}

/// 读取键位映射（键：1..=9 的数字字符；值：分类 id）
pub fn load_keymap() -> HashMap<char, String> {
    let mut out = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(config_path()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(map) = v.get("keymap").and_then(|m| m.as_object()) {
                for (k, val) in map {
                    if let (Some(digit), Some(id)) = (k.parse::<u8>().ok(), val.as_str()) {
                        if (1..=9).contains(&digit) {
                            out.insert(std::char::from_digit(digit as u32, 10).unwrap(), id.to_string());
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn save_keymap(map: &HashMap<char, String>) {
    let mut obj = serde_json::Map::new();
    for (k, v) in map {
        obj.insert(k.to_string(), serde_json::json!(v));
    }
    let doc = serde_json::json!({ "keymap": obj });
    let _ = std::fs::write(config_path(), doc.to_string());
}

/// 用分类列表补全映射：无记录的键位按创建顺序自动分配（不改已有绑定）
pub fn ensure_defaults(map: &mut HashMap<char, String>, categories: &[crate::api_client::Category]) {
    let used: std::collections::HashSet<String> = map.values().cloned().collect();
    let mut next_key = b'1';
    for c in categories {
        if used.contains(&c.id) {
            continue;
        }
        while next_key <= b'9' && map.contains_key(&(next_key as char)) {
            next_key += 1;
        }
        if next_key > b'9' {
            break;
        }
        map.insert(next_key as char, c.id.clone());
        next_key += 1;
    }
}
