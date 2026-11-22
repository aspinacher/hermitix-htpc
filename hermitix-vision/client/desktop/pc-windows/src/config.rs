//! 本地配置：%LOCALAPPDATA%/hermitix-vision/config.json（keymap + lang + theme 等，merge 保存）。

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

fn load_doc() -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn save_doc(obj: serde_json::Map<String, serde_json::Value>) {
    let _ = std::fs::write(config_path(), serde_json::Value::Object(obj).to_string());
}

pub fn get_setting(key: &str) -> Option<String> {
    load_doc().get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

pub fn set_setting(key: &str, value: &str) {
    let mut obj = load_doc();
    obj.insert(key.to_string(), serde_json::json!(value));
    save_doc(obj);
}

pub fn load_keymap() -> HashMap<char, String> {
    let mut out = HashMap::new();
    if let Some(map) = load_doc().get("keymap").and_then(|m| m.as_object()) {
        for (k, val) in map {
            if let (Some(digit), Some(id)) = (k.parse::<u8>().ok(), val.as_str()) {
                if (1..=9).contains(&digit) {
                    out.insert(std::char::from_digit(digit as u32, 10).unwrap(), id.to_string());
                }
            }
        }
    }
    out
}

pub fn save_keymap(map: &HashMap<char, String>) {
    let mut obj = load_doc();
    let mut km = serde_json::Map::new();
    for (k, v) in map {
        km.insert(k.to_string(), serde_json::json!(v));
    }
    obj.insert("keymap".into(), serde_json::json!(km));
    save_doc(obj);
}

pub fn ensure_defaults(map: &mut HashMap<char, String>, categories: &[crate::api_client::Category]) {
    // 自审：清除指向已删除分类的键位（否则数字键打已删 ID=服务端报错；键位永久残留 config）
    let valid: std::collections::HashSet<String> = categories.iter().map(|c| c.id.clone()).collect();
    map.retain(|_, v| valid.contains(v));
    let used: std::collections::HashSet<String> = map.values().cloned().collect();
    let mut next_key = b'1';
    for c in categories {
        if used.contains(&c.id) { continue; }
        while next_key <= b'9' && map.contains_key(&(next_key as char)) { next_key += 1; }
        if next_key > b'9' { break; }
        map.insert(next_key as char, c.id.clone());
        next_key += 1;
    }
}
