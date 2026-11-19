//! 管理员 API（T：首个注册用户=管理员，注册开关 + 用户列表）。
use crate::AuthClient;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminSettings {
    pub registration_open: bool,
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserRow {
    pub id: String,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub disabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsResponse {
    registration_open: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UsersResponse {
    users: Vec<AdminUserRow>,
}

/// 当前角色是否管理员。
pub fn is_admin_role(role: &str) -> bool {
    role == "admin"
}

/// 读取注册开关。
pub fn fetch_admin_settings(client: &AuthClient, token: &str) -> Result<AdminSettings, crate::HermitError> {
    let r: SettingsResponse = client.get_json("/api/admin/settings", token)?;
    Ok(AdminSettings { registration_open: r.registration_open })
}

/// 设置注册开关。
pub fn put_admin_settings(client: &AuthClient, token: &str, open: bool) -> Result<AdminSettings, crate::HermitError> {
    let body = serde_json::json!({ "registrationOpen": open });
    let r: SettingsResponse = client.put_json("/api/admin/settings", &body, token)?;
    Ok(AdminSettings { registration_open: r.registration_open })
}

/// 用户列表。
pub fn fetch_admin_users(client: &AuthClient, token: &str) -> Result<Vec<AdminUserRow>, crate::HermitError> {
    let r: UsersResponse = client.get_json("/api/admin/users", token)?;
    Ok(r.users)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleResponse {
    pub id: String,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisabledResponse {
    pub id: String,
    pub disabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TempPasswordResponse {
    pub id: String,
    pub temp_password: String,
}

/// 切换用户角色（admin|user；自降级服务端 400）。
pub fn set_role(client: &AuthClient, token: &str, user_id: &str, role: &str) -> Result<RoleResponse, crate::HermitError> {
    let body = serde_json::json!({ "role": role });
    client.put_json(&format!("/api/admin/users/{user_id}/role"), &body, token)
}

/// 启用/禁用（自禁用服务端 400；禁用即吊销该用户全部刷新令牌）。
pub fn set_disabled(client: &AuthClient, token: &str, user_id: &str, disabled: bool) -> Result<DisabledResponse, crate::HermitError> {
    let body = serde_json::json!({ "disabled": disabled });
    client.put_json(&format!("/api/admin/users/{user_id}/disabled"), &body, token)
}

/// 重置密码：返回 12 位临时密码（仅此一次展示）。
pub fn reset_password(client: &AuthClient, token: &str, user_id: &str) -> Result<TempPasswordResponse, crate::HermitError> {
    let body = serde_json::json!({});
    client.post_json(&format!("/api/admin/users/{user_id}/reset-password"), &body, Some(token))
}

// ===== 游戏目录台（目录中心 C1d 服务端 API 对接，C3d UI 消费）=====

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminGameRow {
    pub id: String,
    pub title: String,
    pub normalized_title: String,
    pub summary: Option<String>,
    pub release_date: Option<String>,
    pub cover_url: Option<String>,
    pub rating: Option<f64>,
    pub version: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GamesResponse {
    games: Vec<AdminGameRow>,
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub imported: usize,
    pub skipped: usize,
}

/// 查询串百分号编码（无 url 依赖的最小实现，RFC3986 unreserved 之外全编码）。
fn enc_query(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameUpsert {
    pub title: String,
    pub summary: Option<String>,
    pub release_date: Option<String>,
    pub cover_url: Option<String>,
    pub rating: Option<f64>,
}

/// 目录列表（?q= 归一化标题模糊过滤）。
pub fn fetch_admin_games(client: &AuthClient, token: &str, q: &str) -> Result<Vec<AdminGameRow>, crate::HermitError> {
    let r: GamesResponse = client.get_json(&format!("/api/admin/games?q={}&limit=200", enc_query(q.trim())), token)?;
    Ok(r.games)
}

/// 新建目录条目（全局，user_id NULL；服务端写 journal 供客户端拉取）。
pub fn create_game(client: &AuthClient, token: &str, body: &GameUpsert) -> Result<AdminGameRow, crate::HermitError> {
    client.post_json("/api/admin/games", body, Some(token))
}

/// 编辑目录条目（服务端版本自增 + journal，客户端 LWW 应用）。
pub fn update_game(client: &AuthClient, token: &str, id: &str, body: &GameUpsert) -> Result<AdminGameRow, crate::HermitError> {
    client.put_json(&format!("/api/admin/games/{id}"), body, token)
}

/// 批量导入（POST /api/admin/games:batch）：行已由客户端解析为结构化数据。
pub fn import_games(client: &AuthClient, token: &str, rows: &[GameUpsert]) -> Result<ImportResult, crate::HermitError> {
    let body = serde_json::json!({ "games": rows });
    client.post_json("/api/admin/games:batch", &body, Some(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_settings() {
        let r: SettingsResponse = serde_json::from_str("{\"registrationOpen\":false}").unwrap();
        assert!(!r.registration_open);
    }

    #[test]
    fn parses_users_with_role() {
        let json = "{\"users\":[{\"id\":\"u1\",\"username\":\"alice\",\"email\":\"a@b.c\",\"displayName\":\"A\",\"role\":\"admin\",\"disabled\":false,\"createdAt\":\"2026-01-01\"},{\"id\":\"u2\",\"username\":\"bob\",\"email\":\"\",\"displayName\":\"\",\"role\":\"user\",\"disabled\":true,\"createdAt\":\"2026-01-02\"}]}";
        let r: UsersResponse = serde_json::from_str(json).unwrap();
        assert_eq!(r.users.len(), 2);
        assert_eq!(r.users[0].username, "alice");
        assert!(!r.users[0].disabled);
        assert!(is_admin_role(&r.users[0].role));
        assert_eq!(r.users[1].username, "bob");
        assert!(r.users[1].disabled);
        assert!(!is_admin_role(&r.users[1].role));
    }

    #[test]
    fn parses_role_disabled_temp_responses() {
        let r: RoleResponse = serde_json::from_str("{\"id\":\"u1\",\"role\":\"user\"}").unwrap();
        assert_eq!(r.role, "user");
        let d: DisabledResponse = serde_json::from_str("{\"id\":\"u1\",\"disabled\":true}").unwrap();
        assert!(d.disabled);
        let t: TempPasswordResponse = serde_json::from_str("{\"id\":\"u1\",\"tempPassword\":\"Ab3defGhJk2L\"}").unwrap();
        assert_eq!(t.temp_password, "Ab3defGhJk2L");
    }

    #[test]
    fn role_check() {
        assert!(is_admin_role("admin"));
        assert!(!is_admin_role("user"));
        assert!(!is_admin_role(""));
    }

    #[test]
    fn parses_games_response() {
        let json = r#"{"games":[{"id":"g1","title":"Contra","normalizedTitle":"contra","summary":null,"releaseDate":"2020-01-02","coverUrl":null,"rating":8.5,"version":3}]}"#;
        let r: GamesResponse = serde_json::from_str(json).unwrap();
        assert_eq!(r.games.len(), 1);
        assert_eq!(r.games[0].title, "Contra");
        assert_eq!(r.games[0].release_date.as_deref(), Some("2020-01-02"));
        assert_eq!(r.games[0].rating, Some(8.5));
        assert!(r.games[0].summary.is_none());
    }

    #[test]
    fn parses_import_result() {
        let r: ImportResult = serde_json::from_str(r#"{"imported":5,"skipped":2}"#).unwrap();
        assert_eq!(r.imported, 5);
        assert_eq!(r.skipped, 2);
    }

    #[test]
    fn encodes_query_component() {
        assert_eq!(enc_query("Contra 三国 2"), "Contra%20%E4%B8%89%E5%9B%BD%202");
        assert_eq!(enc_query("a&b=c"), "a%26b%3Dc");
        assert_eq!(enc_query("safe-name.1~_"), "safe-name.1~_");
    }
}