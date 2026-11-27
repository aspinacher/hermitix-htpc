//! Steam 本地库集成（T-E8-01/02/03）：VDF 解析、libraryfolders 定位、steam:// 启动。

pub mod covers;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 极简 Valve VDF（KeyValues）解析器：容错、忽略坏行（ADR：VDF 无稳定契约）。
/// 返回嵌套 map；数组语义（多值 key）由调用方按 key 重复处理。
pub fn parse_vdf(text: &str) -> Result<VdfValue, String> {
    let tokens = tokenize_vdf(text);
    let mut pos = 0usize;
    let value = parse_block(&tokens, &mut pos, true)?;
    Ok(value)
}

#[derive(Debug, Clone, PartialEq)]
pub enum VdfValue {
    Str(String),
    Map(HashMap<String, Vec<VdfValue>>),
}

impl VdfValue {
    pub fn get(&self, key: &str) -> Option<&VdfValue> {
        match self {
            VdfValue::Map(m) => m.get(key).and_then(|v| v.first()),
            _ => None,
        }
    }

    pub fn get_all(&self, key: &str) -> Vec<&VdfValue> {
        match self {
            VdfValue::Map(m) => m.get(key).map(|v| v.iter().collect()).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            VdfValue::Str(s) => Some(s),
            _ => None,
        }
    }

    /// 深度取值："a/b/c" 路径。
    pub fn path(&self, path: &str) -> Option<&VdfValue> {
        let mut cur = self;
        for seg in path.split('/') {
            cur = cur.get(seg)?;
        }
        Some(cur)
    }
}

fn tokenize_vdf(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '{' || c == '}' {
            tokens.push(String::from(c));
            i += 1;
        } else if c == '"' {
            i += 1;
            let mut s = String::new();
            while i < chars.len() {
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                if chars[i] == '\\' && i + 1 < chars.len() {
                    s.push(chars[i + 1]);
                    i += 2;
                } else {
                    s.push(chars[i]);
                    i += 1;
                }
            }
            tokens.push(s);
        } else if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else {
            let mut s = String::new();
            while i < chars.len() {
                let ci = chars[i];
                if ci.is_whitespace() || ci == '{' || ci == '}' || ci == '"' {
                    break;
                }
                s.push(ci);
                i += 1;
            }
            if !s.is_empty() {
                tokens.push(s);
            }
        }
    }
    tokens
}

fn parse_block(tokens: &[String], pos: &mut usize, expect_key: bool) -> Result<VdfValue, String> {
    let mut map: HashMap<String, Vec<VdfValue>> = HashMap::new();
    while *pos < tokens.len() {
        let tok = &tokens[*pos];
        if tok == "}" {
            *pos += 1;
            return Ok(VdfValue::Map(map));
        }
        let key = tok.clone();
        *pos += 1;
        if *pos >= tokens.len() {
            break; // 容错：坏结尾
        }
        let next = &tokens[*pos];
        if next == "{" {
            *pos += 1;
            let sub = parse_block(tokens, pos, false)?;
            map.entry(key).or_default().push(sub);
        } else {
            let val = VdfValue::Str(next.clone());
            *pos += 1;
            map.entry(key).or_default().push(val);
        }
    }
    if expect_key {
        Ok(VdfValue::Map(map))
    } else {
        Ok(VdfValue::Map(map))
    }
}

/// 定位 Steam 库目录（T-E8-01）：注册表回退常见路径 + libraryfolders.vdf 解析。
pub fn find_steam_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    // 常见安装位置
    let candidates: Vec<PathBuf> = vec![
        std::env::var("ProgramFiles(x86)")
            .map(|p| PathBuf::from(p).join("Steam"))
            .unwrap_or_default(),
        std::env::var("ProgramFiles").map(|p| PathBuf::from(p).join("Steam")).unwrap_or_default(),
        std::env::var("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Steam")).unwrap_or_default(),
        PathBuf::from("C:\\Program Files (x86)\\Steam"),
    ];
    for c in candidates {
        if c.is_empty() {
            continue;
        }
        if c.join("steamapps").exists() || c.join("Steam.exe").exists() || c.join("steam.exe").exists() {
            roots.push(c);
        }
    }
    roots
}

/// 从 Steam 根目录解析全部库文件夹（含 libraryfolders.vdf 中的额外路径）。
pub fn parse_library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![steam_root.to_path_buf()];
    let vdf = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(&vdf) {
        if let Ok(v) = parse_vdf(&text) {
            // libraryfolders/libraryfolders/<n>/path（数字键）
            if let Some(VdfValue::Map(libs)) = v.path("libraryfolders") {
                let mut keys: Vec<&String> = libs.keys().collect();
                keys.sort();
                for k in keys {
                    if let Some(entry) = libs.get(k).and_then(|v| v.first()) {
                        if let Some(p) = entry.get("path").and_then(|v| v.as_str()) {
                            let pb = PathBuf::from(p);
                            if !out.contains(&pb) {
                                out.push(pb);
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// 解析单个 appmanifest_*.acf → (appid, name, installdir, size_mb)。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamApp {
    pub appid: String,
    pub name: String,
    pub install_dir: String,
    pub size_mb: Option<f64>,
    pub library_path: PathBuf,
}

/// 从库目录读取全部已安装应用（T-E8-02：坏文件隔离，单个 acf 失败不影响其余）。
pub fn read_installed_apps(library_path: &Path) -> Vec<SteamApp> {
    let mut out: Vec<SteamApp> = Vec::new();
    let apps_dir = library_path.join("steamapps");
    let Ok(entries) = std::fs::read_dir(&apps_dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue; // 坏文件隔离
        };
        let Ok(v) = parse_vdf(&text) else {
            continue;
        };
        let appid = v.path("AppState/appid").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let app_name = v.path("AppState/name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let installdir = v
            .path("AppState/installdir")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let size_bytes = v
            .path("AppState/SizeOnDisk")
            .and_then(|x| x.as_str())
            .and_then(|s| s.parse::<f64>().ok());
        if appid.is_empty() {
            continue;
        }
        out.push(SteamApp {
            appid,
            name: app_name,
            install_dir: installdir,
            size_mb: size_bytes.map(|b| (b / 1024.0 / 1024.0 * 100.0).round() / 100.0),
            library_path: library_path.to_path_buf(),
        });
    }
    out
}

/// steam:// 启动 URI（T-E8-03）：rungameid / install。
pub fn steam_uri(kind: &str, appid: &str) -> String {
    format!("steam://{kind}/{appid}")
}

/// 一站式扫描：roots → folders → acf，汇总全部已安装 Steam 游戏。
pub fn scan_all_installed() -> Vec<SteamApp> {
    let mut out: Vec<SteamApp> = Vec::new();
    for root in find_steam_roots() {
        for lib in parse_library_folders(&root) {
            for app in read_installed_apps(&lib) {
                if !out.iter().any(|a| a.appid == app.appid) {
                    out.push(app);
                }
            }
        }
    }
    out
}

// ===== 已购游戏（T-E8-05，spec：已购游戏.md）=====

/// 拉取错误分类（驱动设置页/库页 UI 状态）。
#[derive(Debug, Clone, PartialEq)]
pub enum OwnedFetchError {
    Unauthorized,          // key 无效/未授权（401/403）
    RateLimited,           // 429
    Unreachable,           // 5xx/网络/DNS
    Malformed,             // 200 但 JSON 结构不符
}

impl std::fmt::Display for OwnedFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            OwnedFetchError::Unauthorized => "API Key 无效，请检查设置",
            OwnedFetchError::RateLimited => "Steam 限流，稍后重试",
            OwnedFetchError::Unreachable => "Steam 服务不可达",
            OwnedFetchError::Malformed => "Steam 返回数据无法解析",
        };
        write!(f, "{s}")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnedGame {
    pub appid: u64,
    pub name: String,
    pub playtime_forever_mins: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnedSummary {
    pub games: Vec<OwnedGame>,
}

/// 解析 GetOwnedGames 响应（纯函数，可单测）：
/// `{"response":{"game_count":N,"games":[{"appid","name","playtime_forever"}]}}`。
/// `games` 缺失/为空 = 隐私或未拥有（正常表现，返回空列表而非错误）。
pub fn parse_owned_games(json: &str) -> Result<OwnedSummary, OwnedFetchError> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| OwnedFetchError::Malformed)?;
    let response = v.get("response").ok_or(OwnedFetchError::Malformed)?;
    if response.is_null() {
        return Ok(OwnedSummary { games: Vec::new() });
    }
    let empty = Vec::new();
    let games = response.get("games").and_then(|g| g.as_array()).unwrap_or(&empty);
    let mut out = Vec::with_capacity(games.len());
    for g in games {
        let appid = g.get("appid").and_then(|a| a.as_u64()).unwrap_or(0);
        let name = g.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
        let playtime = g.get("playtime_forever").and_then(|p| p.as_i64()).unwrap_or(0);
        if appid > 0 && !name.is_empty() {
            out.push(OwnedGame { appid, name, playtime_forever_mins: playtime });
        }
    }
    Ok(OwnedSummary { games: out })
}

/// 拉取已购游戏（客户端直连 Steam Web API；凭据由调用方从 keyring/settings 取）。
pub fn fetch_owned_games(api_key: &str, steam_id: &str) -> Result<OwnedSummary, OwnedFetchError> {
    if api_key.trim().is_empty() || steam_id.trim().is_empty() {
        return Err(OwnedFetchError::Unauthorized);
    }
    let url = format!(
        "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/?steamid={}&key={}&include_appinfo=1&include_played_free_games=1&format=json",
        steam_id.trim(), api_key.trim()
    );
    let http = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|_| OwnedFetchError::Unreachable)?;
    let resp = http.get(&url).send().map_err(|_| OwnedFetchError::Unreachable)?;
    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(OwnedFetchError::Unauthorized);
    }
    if status.as_u16() == 429 {
        return Err(OwnedFetchError::RateLimited);
    }
    if !status.is_success() {
        return Err(OwnedFetchError::Unreachable);
    }
    let body = resp.text().map_err(|_| OwnedFetchError::Unreachable)?;
    parse_owned_games(&body)
}
