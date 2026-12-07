// sync platform (rule-22 split)

/// 本机平台标识（与服务端模板/档案列同口径：windows|linux|macos；x86_64→x64，aarch64→arm64）。
pub fn local_platform() -> (String, String) {
    (
        String::from(std::env::consts::OS),
        arch_alias(std::env::consts::ARCH),
    )
}

#[allow(unused_imports)]
use super::outbox::mark_full_resync;
#[allow(unused_imports)]
use super::wire::ChangeWire;
#[allow(unused_imports)]
use sqlx::SqlitePool;
pub(crate) fn arch_alias(a: &str) -> String {
    match a {
        "x86_64" | "amd64" => String::from("x64"),
        "aarch64" => String::from("arm64"),
        other => String::from(other),
    }
}

/// 档案是否属于本机平台（P7：不同设备模拟器不同，按平台过滤应用；payload 缺字段按匹配处理）。
pub fn profile_matches_local_platform(os: Option<&str>, arch: Option<&str>) -> bool {
    let (local_os, local_arch) = local_platform();
    let os_ok = os
        .map(|o| o.eq_ignore_ascii_case(&local_os))
        .unwrap_or(true);
    let arch_ok = arch
        .map(|a| a.eq_ignore_ascii_case(&local_arch))
        .unwrap_or(true);
    os_ok && arch_ok
}

/// 从 payload 取 (game_id, tag_id)，缺失时退回解析复合 id "gameId:tagId"（快照 id 口径）。
pub(crate) fn tag_pair(c: &ChangeWire) -> Option<(String, String)> {
    if let Some(p) = &c.payload {
        let g = p.get("game_id").and_then(|v| v.as_str());
        let t = p.get("tag_id").and_then(|v| v.as_str());
        if let (Some(g), Some(t)) = (g, t) {
            if !g.is_empty() && !t.is_empty() {
                return Some((String::from(g), String::from(t)));
            }
        }
    }
    c.entity_id
        .split_once(':')
        .map(|(a, b)| (String::from(a), String::from(b)))
}

/// game_tags 关联（P5）：以 payload 为准落库（键为复合，客户端表无版本列，幂等插入）。
pub(crate) async fn apply_game_tag(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    let Some((gid, tid)) = tag_pair(c) else {
        return Ok(());
    };
    sqlx::query("INSERT OR IGNORE INTO game_tags(game_id, tag_id) VALUES(?, ?)")
        .bind(&gid)
        .bind(&tid)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("apply game_tags: {e}"))
}

pub(crate) async fn delete_game_tag(pool: &SqlitePool, c: &ChangeWire) -> Result<(), String> {
    let Some((gid, tid)) = tag_pair(c) else {
        return Ok(());
    };
    sqlx::query("DELETE FROM game_tags WHERE game_id = ? AND tag_id = ?")
        .bind(&gid)
        .bind(&tid)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete game_tags: {e}"))
}

/// 模拟器档案（P7）：按本机 os/arch 过滤应用——异平台档案不入本机库。
pub(crate) async fn apply_emulator_profile(
    pool: &SqlitePool,
    c: &ChangeWire,
) -> Result<(), String> {
    let Some(p) = &c.payload else { return Ok(()) };
    let os = p.get("os").and_then(|v| v.as_str());
    let arch = p.get("arch").and_then(|v| v.as_str());
    if !profile_matches_local_platform(os, arch) {
        return Ok(()); // 异平台档案静默跳过
    }
    let (local_os, _) = local_platform();
    let os_val = match os {
        Some(o) => String::from(o),
        None => local_os,
    };
    let id = p
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(c.entity_id.as_str());
    let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let system = p.get("system_name").and_then(|v| v.as_str()).unwrap_or("");
    let exe = p.get("executable_path").and_then(|v| v.as_str());
    let args = p
        .get("args_template")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let exts = p
        .get("rom_extensions")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let mode = p
        .get("launch_mode")
        .and_then(|v| v.as_str())
        .unwrap_or("direct");
    let updated = c.updated_at.clone().unwrap_or_default();
    sqlx::query(
        "INSERT INTO emulator_profiles(id, name, system_name, os, scope, executable_path, args_template, rom_extensions, launch_mode, is_template, created_at, updated_at, version, deleted) VALUES(?, ?, ?, ?, 'synced', ?, ?, ?, ?, 0, ?, ?, ?, 0) ON CONFLICT(id) DO UPDATE SET name=excluded.name, system_name=excluded.system_name, os=excluded.os, executable_path=excluded.executable_path, args_template=excluded.args_template, rom_extensions=excluded.rom_extensions, launch_mode=excluded.launch_mode, updated_at=excluded.updated_at, version=excluded.version, deleted=0 WHERE excluded.version > emulator_profiles.version",
    )
    .bind(id)
    .bind(name)
    .bind(system)
    .bind(&os_val)
    .bind(exe)
    .bind(args)
    .bind(exts)
    .bind(mode)
    .bind(&updated)
    .bind(&updated)
    .bind(c.version)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("apply emulator_profiles: {e}"))
}

/// 档案删除：硬删（本地列表按 is_template=0 过滤，软删行仍会出现在列表）。
pub(crate) async fn delete_emulator_profile_sync(
    pool: &SqlitePool,
    c: &ChangeWire,
) -> Result<(), String> {
    sqlx::query("DELETE FROM core_mappings WHERE profile_id = ?")
        .bind(&c.entity_id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete profile mappings: {e}"))?;
    sqlx::query("DELETE FROM emulator_profiles WHERE id = ?")
        .bind(&c.entity_id)
        .execute(pool)
        .await
        .map(|_| ())
        .map_err(|e| format!("delete emulator_profiles: {e}"))
}

/// 请求全量重同步（#109：sync_state.full_resync=1，下一轮 pull 以 cursor=0 拉快照；
/// 游标不清零——只增不回退）。
pub async fn request_resync(pool: &SqlitePool) -> Result<(), String> {
    mark_full_resync(pool).await
}

/// camelCase 键 → snake_case（全量桶行归一：normalizedTitle→normalized_title 等；
/// 客户端推送与 journal 存储的 payload 本就是 snake_case，只有快照桶行是 camelCase）。
pub(crate) fn camel_key(k: &str) -> String {
    let mut s = String::with_capacity(k.len() + 4);
    for ch in k.chars() {
        if ch.is_ascii_uppercase() {
            s.push('_');
            s.push(ch.to_ascii_lowercase());
        } else {
            s.push(ch);
        }
    }
    s
}

pub(crate) fn camel_to_snake(v: &serde_json::Value) -> serde_json::Value {
    let Some(obj) = v.as_object() else {
        return v.clone();
    };
    let mut out = serde_json::Map::new();
    for (k, val) in obj {
        out.insert(camel_key(k), val.clone());
    }
    serde_json::Value::Object(out)
}

/// 全量快照复数桶键 → 单数实体名（服务端 SUPPORTED_ENTITIES 白名单口径，#109）。
pub(crate) fn singular_of(bucket: &str) -> Option<&'static str> {
    match bucket {
        "games" => Some("game"),
        "favorites" => Some("favorite"),
        "tags" => Some("tag"),
        "game_tags" => Some("game_tag"),
        "emulator_profiles" => Some("emulator_profile"),
        _ => None,
    }
}
