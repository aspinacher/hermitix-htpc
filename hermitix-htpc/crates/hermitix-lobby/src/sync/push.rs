//! 目录中心 C2b：编辑/关联/档案 CRUD 的本地写入 + sync_outbox 入队封装（tags 模式复用）。
//! UI 接线在 C3 由后续批次完成；本层只保证「本地已写 + 变更已入队」两件事原子地做完。
//! M2 拍平：hermit_db 引用 → crate::db（games_ui/profiles）。
use sqlx::SqlitePool;

use crate::sync::{enqueue, local_platform};

fn now_millis() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{now}")
}

/// JSON 字符串转义（标题/简介为用户输入，入 payload 前必须转义）。
///
/// 修因（lobby 打磨轮 D12）：旧实现只 `replace('\\',...).replace('"',...)`，控制字符
/// （换行/制表符/CR 及其他 U+0000..U+001F）原样留在 payload 里 → `collect_outbox`
/// 的 `from_str::<Value>(p).ok()` 将其静默降级为 `payload=None` 且 outbox 行照记
/// pushed=1 = **用户编辑永久丢失、零报错**。本实现按 RFC 8259 §7 转义全部控制字符
/// （Cc 类别，含 DEL），其余字符原样（UTF-8 合法）。
fn json_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

/// game upsert payload 组装（纯函数，抽出自 push_game_profile 以便单测）。
/// 入参均已由调用方过滤（空串剔除），本函数对 rating 再自守一道有限性过滤：
/// `format!("{r}")` 裸拼 NaN/±inf 产出非法 JSON（D12），组装层不信任任何调用方。
/// 基串不带收尾 '}'：可选字段随后 append，末尾统一 push('}')
///（#109 修正：基串曾多一个 }}，可选字段被拼到闭合括号外 → 非法 JSON）。
#[allow(clippy::too_many_arguments)]
fn game_payload(
    game_id: &str,
    title: &str,
    normalized: &str,
    version: i64,
    summary: Option<&str>,
    release_date: Option<&str>,
    cover_url: Option<&str>,
    rating: Option<f64>,
) -> String {
    let mut payload = format!(
        "{{\"id\":\"{}\",\"title\":\"{}\",\"normalized_title\":\"{}\",\"version\":{}",
        json_esc(game_id),
        json_esc(title),
        json_esc(normalized),
        version
    );
    if let Some(s) = summary {
        payload.push_str(&format!(",\"summary\":\"{}\"", json_esc(s)));
    }
    if let Some(d) = release_date {
        payload.push_str(&format!(",\"release_date\":\"{}\"", json_esc(d)));
    }
    if let Some(u) = cover_url {
        payload.push_str(&format!(",\"cover_url\":\"{}\"", json_esc(u)));
    }
    if let Some(r) = rating.filter(|r| r.is_finite()) {
        payload.push_str(&format!(",\"rating\":{r}"));
    }
    payload.push('}');
    payload
}

/// P4 游戏资料编辑：本地 upsert + outbox 入队。
/// 版本 = 本地行版本 + 1（服务端 LWW 按 version 比较，常量版本会使第二次编辑被判 server-newer 冲突）。
#[allow(clippy::too_many_arguments)]
pub async fn push_game_profile(
    pool: &SqlitePool,
    game_id: &str,
    title: &str,
    summary: Option<&str>,
    release_date: Option<&str>,
    cover_url: Option<&str>,
    rating: Option<f64>,
) -> Result<(), String> {
    let cur: Option<(i64,)> = sqlx::query_as("SELECT version FROM games WHERE id = ?")
        .bind(game_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("game read: {e}"))?;
    let next_version = cur.map(|(v,)| v).unwrap_or(0) + 1;
    let normalized = title.to_lowercase();
    let now = now_millis();

    // 可选字段一次过滤、本地写与 payload 共用（读 wrote 同判据，D12 第三处判据统一）：
    // 空串 = 未提供；rating 非有限（NaN/±inf）不入 payload——`format!("{r}")` 裸拼
    // 产生非法 JSON 同样被 collect_outbox 静默丢弃（D12）。
    let summary_f = summary.filter(|s| !s.is_empty());
    let release_f = release_date.filter(|s| !s.is_empty());
    let cover_f = cover_url.filter(|s| !s.is_empty());
    let rating_f = rating.filter(|r| r.is_finite());

    sqlx::query(
        "INSERT INTO games(id, title, normalized_title, summary, release_date, cover_url, rating, version, updated_at, deleted) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, 0) ON CONFLICT(id) DO UPDATE SET title=excluded.title, normalized_title=excluded.normalized_title, summary=excluded.summary, release_date=excluded.release_date, cover_url=excluded.cover_url, rating=excluded.rating, version=excluded.version, updated_at=excluded.updated_at",
    )
    .bind(game_id)
    .bind(title)
    .bind(&normalized)
    .bind(summary_f)
    .bind(release_f)
    .bind(cover_f)
    .bind(rating_f)
    .bind(next_version)
    .bind(&now)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| format!("game write: {e}"))?;

    // 基串不带收尾 '}'：可选字段（summary/release_date/cover_url/rating）随后 append，
    // 末尾统一 push('}')（#109 修正：基串曾多一个 }}，可选字段被拼到闭合括号外 → 非法 JSON）。
    let payload = game_payload(
        game_id,
        title,
        &normalized,
        next_version,
        summary_f,
        release_f,
        cover_f,
        rating_f,
    );
    enqueue(
        pool,
        "game",
        game_id,
        "upsert",
        Some(&payload),
        next_version,
        &now,
        false,
    )
    .await
}

/// P5 game_tags 关联：本地集合写入（复用 games_ui::set_game_tags 事务）+ 差量入队。
/// 新增 → upsert、移除 → delete，payload 均带 {game_id, tag_id}（服务端按 payload 定位复合键）。
/// 前置条件：该游戏已通过 games upsert 上传（服务端 game_tags 有 FK）。
pub async fn push_game_tags_set(
    pool: &SqlitePool,
    game_id: &str,
    tag_ids: &[String],
) -> Result<(), String> {
    let current: Vec<(String,)> = sqlx::query_as("SELECT tag_id FROM game_tags WHERE game_id = ?")
        .bind(game_id)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("game_tags read: {e}"))?;
    let before: std::collections::HashSet<&str> = current.iter().map(|(t,)| t.as_str()).collect();
    let after: std::collections::HashSet<&str> = tag_ids.iter().map(|s| s.as_str()).collect();

    crate::db::games_ui::set_game_tags(pool, game_id, tag_ids)
        .await
        .map_err(|e| format!("game_tags write: {e}"))?;

    let now = now_millis();
    for tid in tag_ids {
        if !before.contains(tid.as_str()) {
            let payload = format!(
                "{{\"game_id\":\"{}\",\"tag_id\":\"{}\"}}",
                json_esc(game_id),
                json_esc(tid)
            );
            enqueue(
                pool,
                "game_tag",
                &uuid::Uuid::new_v4().to_string(),
                "upsert",
                Some(&payload),
                1,
                &now,
                false,
            )
            .await?;
        }
    }
    for tid in &before {
        if !after.contains(tid) {
            let payload = format!(
                "{{\"game_id\":\"{}\",\"tag_id\":\"{}\"}}",
                json_esc(game_id),
                json_esc(tid)
            );
            enqueue(
                pool,
                "game_tag",
                &uuid::Uuid::new_v4().to_string(),
                "delete",
                Some(&payload),
                1,
                &now,
                false,
            )
            .await?;
        }
    }
    Ok(())
}

fn profile_payload(
    id: &str,
    name: &str,
    system_name: &str,
    exe: &str,
    args: &str,
    exts: &str,
    mode: &str,
) -> String {
    let (os, arch) = local_platform();
    format!(
        "{{\"id\":\"{}\",\"name\":\"{}\",\"system_name\":\"{}\",\"os\":\"{}\",\"arch\":\"{}\",\"executable_path\":\"{}\",\"args_template\":\"{}\",\"rom_extensions\":\"{}\",\"launch_mode\":\"{}\"}}",
        json_esc(id),
        json_esc(name),
        json_esc(system_name),
        json_esc(&os),
        json_esc(&arch),
        json_esc(exe),
        json_esc(args),
        json_esc(exts),
        json_esc(mode)
    )
}

/// P7 档案新建：本地建档（新 id，v1）+ 入队。os/arch 取本机平台。
#[allow(clippy::too_many_arguments)]
pub async fn push_profile_create(
    pool: &SqlitePool,
    name: &str,
    system_name: &str,
    executable_path: &str,
    args_template: &str,
    rom_extensions: &str,
    launch_mode: &str,
) -> Result<String, String> {
    let (os, _) = local_platform();
    let id = crate::db::profiles::add_profile(
        pool,
        name,
        system_name,
        &os,
        executable_path,
        args_template,
        rom_extensions,
        launch_mode,
    )
    .await
    .map_err(|e| format!("profile create: {e}"))?;
    let payload = profile_payload(
        &id,
        name,
        system_name,
        executable_path,
        args_template,
        rom_extensions,
        launch_mode,
    );
    enqueue(
        pool,
        "emulator_profile",
        &id,
        "upsert",
        Some(&payload),
        1,
        &now_millis(),
        false,
    )
    .await?;
    Ok(id)
}

/// P7 档案编辑：本地更新 + 本地版本 +1 + 入队（LWW 真实生效）。
pub async fn push_profile_update(
    pool: &SqlitePool,
    id: &str,
    name: &str,
    system_name: &str,
    executable_path: &str,
    args_template: &str,
    rom_extensions: &str,
) -> Result<(), String> {
    let cur: Option<(i64,)> = sqlx::query_as("SELECT version FROM emulator_profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("profile read: {e}"))?;
    let Some((version,)) = cur else {
        return Err(format!("profile not found: {id}"));
    };
    let next = version + 1;
    crate::db::profiles::update_profile(
        pool,
        id,
        name,
        system_name,
        executable_path,
        args_template,
        rom_extensions,
    )
    .await
    .map_err(|e| format!("profile update: {e}"))?;
    // launch_mode 不在编辑表单内：保持原值，并同步本地版本列（下次编辑继续单调）
    let mode: Option<(String,)> =
        sqlx::query_as("SELECT launch_mode FROM emulator_profiles WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("profile read: {e}"))?;
    let launch_mode = mode.map(|(m,)| m).unwrap_or_else(|| String::from("direct"));
    sqlx::query("UPDATE emulator_profiles SET version = ? WHERE id = ?")
        .bind(next)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| format!("profile version bump: {e}"))?;
    let payload = profile_payload(
        id,
        name,
        system_name,
        executable_path,
        args_template,
        rom_extensions,
        &launch_mode,
    );
    enqueue(
        pool,
        "emulator_profile",
        id,
        "upsert",
        Some(&payload),
        next,
        &now_millis(),
        false,
    )
    .await
}

/// P7 档案删除：本地硬删（含 core_mappings）+ 入队（版本 = 本地版本 + 1）。
pub async fn push_profile_delete(pool: &SqlitePool, id: &str) -> Result<(), String> {
    let cur: Option<(i64,)> = sqlx::query_as("SELECT version FROM emulator_profiles WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("profile read: {e}"))?;
    crate::db::profiles::delete_profile(pool, id)
        .await
        .map_err(|e| format!("profile delete: {e}"))?;
    let next = cur.map(|(v,)| v).unwrap_or(0) + 1;
    enqueue(
        pool,
        "emulator_profile",
        id,
        "delete",
        None,
        next,
        &now_millis(),
        false,
    )
    .await
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_esc_escapes_quotes_backslashes_and_control_chars() {
        assert_eq!(json_esc("a\"b\\c"), "a\\\"b\\\\c");
        assert_eq!(json_esc("l1\nl2"), "l1\\nl2");
        assert_eq!(json_esc("t\tr"), "t\\tr");
        assert_eq!(json_esc("c\rc"), "c\\rc");
        // 其他控制字符走 \u00XX（NUL/BEL/0x1F）
        assert_eq!(json_esc("\u{0000}\u{001F}"), "\\u0000\\u001F");
        // DEL（U+007F）亦转义——\u007F 是合法 JSON 转义序列
        assert_eq!(json_esc("\u{007F}"), "\\u007F");
    }

    #[test]
    fn game_payload_always_valid_json() {
        // D12 回归：含引号/反斜杠/换行/制表符/CR 的用户输入，组出的 payload 必须是
        // 可反序列化的合法 JSON——collect_outbox 对非法 payload 静默降级为 None
        // 且 outbox 照记 pushed=1 = 用户编辑永久丢失（旧 json_esc 在此产生非法 JSON）。
        let p = game_payload(
            "g1",
            "He said \"hi\"\n第二行\t制表",
            "he said \"hi\" 第二行 制表",
            5,
            Some("简介带\\反斜杠\r回车"),
            Some("2020-01-01"),
            Some("http://c/a b.png"),
            Some(8.5),
        );
        let v: serde_json::Value = serde_json::from_str(&p).expect("payload must be valid JSON");
        assert_eq!(v["title"], "He said \"hi\"\n第二行\t制表");
        assert_eq!(v["summary"], "简介带\\反斜杠\r回车");
        assert_eq!(v["cover_url"], "http://c/a b.png");
        assert_eq!(v["rating"], 8.5);
    }

    #[test]
    fn non_finite_rating_excluded_from_payload() {
        // D12 第二半：NaN/±inf rating 的 format! 裸拼产生非法 JSON 同被静默丢弃；
        // 过滤后 payload 恒合法且不含 rating 键（本地 bind 侧已先行过滤，此处防回归）。
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let p = game_payload("g1", "T", "t", 2, None, None, None, Some(bad));
            let v: serde_json::Value = serde_json::from_str(&p).expect("valid JSON");
            assert!(
                v.get("rating").is_none(),
                "non-finite rating must be dropped"
            );
        }
        let ok = game_payload("g1", "T", "t", 2, None, None, None, Some(7.25));
        let v: serde_json::Value = serde_json::from_str(&ok).unwrap();
        assert_eq!(v["rating"], 7.25);
    }

    #[test]
    fn profile_payload_escapes_paths_and_quotes() {
        // Windows 路径反斜杠 + 中文引号 + 换行：round-trip 一致（旧实现非法 JSON）
        let p = profile_payload(
            "p1",
            "我的\"模拟器\"\n",
            "多系统",
            "C:\\Program Files\\RetroArch\\retroarch.exe",
            "-L {core} \"{rom}\"",
            "zip;nes",
            "retroarch",
        );
        let v: serde_json::Value = serde_json::from_str(&p).expect("valid JSON");
        assert_eq!(
            v["executable_path"],
            "C:\\Program Files\\RetroArch\\retroarch.exe"
        );
        assert_eq!(v["name"], "我的\"模拟器\"\n");
    }
}
