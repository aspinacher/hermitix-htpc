//! S1.5 契约盘点门禁（M0 出口硬条件；00 主文档 §5.4 / 接口契约 04 §1.6 执行规约）。
//!
//! 用户裁决（2026-11-26）：重构方案以**功能点设计为纲**；当前本地代码仅作
//! ①服务端契约事实证据、②迁移追溯参考，不驱动设计。本门禁据此执行：
//! - 硬判定只认服务端契约（目标系统事实）与端点自洽；
//! - 「旧客户端消费点」为迁移追溯信息列——填不填、填什么，不影响 status；
//! - gap 的语义是「功能点需要但服务端契约未提供（走 04 §1.5 降级矩阵）」，
//!   不是「旧客户端没消费」；旧客户端怪癖不得进入目标态契约判定。
//!
//! 零网络、零进程外依赖：服务端实跑样本回填后的 mockito 进程内回归随 M1
//! net client 落地启用（测试验收 07 §1.2 ④）。铁律：本文件不设任何 ignore
//! 属性、不出现任何网络不可达旁路（07 §1.5，由 xtask test 禁跳扫描兜底）。

use serde_json::Value;
use std::path::{Path, PathBuf};

/// 12 列口径（04 §1.6，顺序固定；md 表头列名与本常量一一对应）。
const COLUMNS: [&str; 12] = [
    "端点",
    "方法",
    "域",
    "响应形态",
    "实体命名风格",
    "错误码集",
    "鉴权",
    "分页语义",
    "服务端",
    "旧客户端消费点",
    "差异编号",
    "状态",
];

struct DomainSpec {
    dir: &'static str,
    key: &'static str,
    min_rows: usize,
    envelope: &'static str,
    gate: &'static str,
    /// 域主信封例外端点（04 §2.1 订正实证）：`(端点 id, 期望 response_form)`。
    /// 用途：个别端点服务端走 `raw()` 直写（裸字节），与域主信封不同但均已源码实证，
    /// 逐 id 白名单豁免，不破坏域级均匀信封判定。依据：00 §10.5 解冻批 A2。
    envelope_exceptions: &'static [(&'static str, &'static str)],
}

/// 行数下限 = 文档口径（auth 17 / media 42 / lobby 38 / office 11 / learn 11；vision 45、music/book 为 L2 实测预留；files 绿地 0）。
/// auth 17 = S1.5 实测复核（AuthEndpoints.java L32-50 实注册 17 处，修正 be-04 估计值 16）。
/// office 11 = docs-plugin 注册 15 路由中客户端契约面 11 条（JSON API，Host 信封）；
///   另 4 条编辑器静态路由走 raw() 无信封且为浏览器 SPA 资产，不入门禁契约面（盘点 md §4 T-OFFICE-01 留证）。
/// learn 11 = LearnEndpoints.java:44-63 实测注册 11 条（G16 SEV-1 修复后属主校验全量）。
/// files 绿地 = 服务端零 file 端点实证（9 插件全量检索零命中），endpoint_count=0、不走行数下限。
/// 域主信封（04 §2.1）：media=Raw，auth/lobby/office/vision/music/book/learn/files=Host。
const DOMAINS: &[DomainSpec] = &[
    DomainSpec {
        dir: "通用基础",
        key: "auth",
        min_rows: 17,
        envelope: "Host",
        gate: "M0",
        envelope_exceptions: &[],
    },
    DomainSpec {
        dir: "视频领域",
        key: "media",
        min_rows: 42,
        envelope: "Raw",
        gate: "M0",
        envelope_exceptions: &[],
    },
    DomainSpec {
        dir: "游戏领域",
        key: "lobby",
        min_rows: 38,
        envelope: "Host",
        gate: "M0",
        envelope_exceptions: &[],
    },
    DomainSpec {
        dir: "办公领域",
        key: "office",
        min_rows: 11,
        envelope: "Host",
        gate: "M0",
        envelope_exceptions: &[],
    },
    DomainSpec {
        dir: "学习领域",
        key: "learn",
        min_rows: 11,
        envelope: "Host",
        gate: "M0",
        envelope_exceptions: &[],
    },
    DomainSpec {
        dir: "图片领域",
        key: "vision",
        min_rows: 45,
        envelope: "Host",
        gate: "M2",
        envelope_exceptions: &[("VISION-05", "Raw")],
    },
    DomainSpec {
        dir: "音乐领域",
        key: "music",
        min_rows: 15,
        envelope: "Host",
        gate: "M4",
        envelope_exceptions: &[],
    },
    DomainSpec {
        dir: "书籍领域",
        key: "book",
        min_rows: 6,
        envelope: "Host",
        gate: "M5",
        envelope_exceptions: &[],
    },
    DomainSpec {
        dir: "文件管理",
        key: "files",
        min_rows: 0,
        envelope: "Host",
        gate: "M7",
        envelope_exceptions: &[],
    },
];

fn repo_root() -> PathBuf {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..6 {
        if dir.join("docs").join("需求文档").join("领域细分").is_dir() {
            return dir;
        }
        if !dir.pop() {
            break;
        }
    }
    panic!(
        "S1.5 gate: 找不到 docs/需求文档/领域细分（自 {} 上溯 6 层未果；2026-12-05 目录三树分存重构后新路径）",
        env!("CARGO_MANIFEST_DIR")
    );
}

fn domain_paths(root: &Path, spec: &DomainSpec) -> (PathBuf, PathBuf) {
    let base = root
        .join("docs")
        .join("需求文档")
        .join("领域细分")
        .join(spec.dir);
    (base.join("契约盘点.md"), base.join("基线快照-v1.json"))
}

/// 规则22⑨：契约盘点支持一族文件（母册 + 契约盘点-卷*.md 分卷）视为一份逻辑文档。
fn read_md_family(base: &std::path::Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    let main = base.join("契约盘点.md");
    if main.exists() {
        parts.push(std::fs::read_to_string(&main).unwrap_or_default());
    }
    let mut volumes: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(base) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.contains("契约盘点-卷") && name.ends_with(".md") && name != "契约盘点.md"
            {
                volumes.push(e.path());
            }
        }
    }
    volumes.sort();
    for v in volumes {
        parts.push(std::fs::read_to_string(&v).unwrap_or_default());
    }
    parts.join("\n")
}

fn is_java_ref(s: &str) -> bool {
    match s.rsplit_once(':') {
        Some((file, lines)) if file.ends_with(".java") => {
            !lines.is_empty() && lines.chars().all(|c| c.is_ascii_digit() || c == '-')
        }
        _ => false,
    }
}

fn is_client_ref(s: &str) -> bool {
    match s.rsplit_once(':') {
        Some((file, lines)) if file.ends_with(".rs") || file.ends_with(".kt") => {
            !lines.is_empty() && lines.chars().all(|c| c.is_ascii_digit() || c == '-')
        }
        _ => false,
    }
}

fn validate_domain(spec: &DomainSpec, md: &str, json_text: &str, hard: bool) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();

    let doc: Value = match serde_json::from_str(json_text) {
        Ok(d) => d,
        Err(e) => {
            problems.push(format!("[{}] 基线快照-v1.json 解析失败: {e}", spec.key));
            return problems;
        }
    };

    for (field, want) in [
        ("version", "1"),
        ("domain", spec.key),
        ("domain_dir", spec.dir),
        ("envelope", spec.envelope),
    ] {
        match doc.get(field).and_then(|x| x.as_str()) {
            Some(v) if v == want => {}
            other => problems.push(format!(
                "[{}] 顶层字段 {field} 期望 {want:?}，实际 {other:?}",
                spec.key
            )),
        }
    }
    let src = doc
        .get("baseline_source")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if src.trim().is_empty() {
        problems.push(format!("[{}] baseline_source 不得为空", spec.key));
    }

    let endpoints: Vec<Value> = match doc.get("endpoints").and_then(|x| x.as_array()) {
        Some(a) => a.clone(),
        None => {
            problems.push(format!("[{}] endpoints 必须是数组", spec.key));
            return problems;
        }
    };
    let declared = doc
        .get("endpoint_count")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as usize;
    if declared != endpoints.len() {
        problems.push(format!(
            "[{}] endpoint_count={} 与 endpoints 实际行数 {} 不符",
            spec.key,
            declared,
            endpoints.len()
        ));
    }

    let id_prefix = format!("{}-", spec.key.to_uppercase());
    let methods = ["GET", "POST", "PUT", "DELETE", "WS"];
    let mut diff_or_gap = false;
    let mut md_pairs: Vec<(String, String)> = Vec::new();

    for line in md.lines() {
        if !line.starts_with("| /") {
            continue;
        }
        let cells: Vec<&str> = line.split('|').map(|c| c.trim()).collect();
        if cells.len() == 13 {
            md_pairs.push((cells[1].to_string(), cells[2].to_string()));
        } else {
            problems.push(format!(
                "[{}] md 表格行列数非 12：{:?}",
                spec.key,
                line.split('|').count() - 2
            ));
        }
    }

    for (i, ep) in endpoints.iter().enumerate() {
        let id = ep.get("id").and_then(|x| x.as_str()).unwrap_or("");
        if id.is_empty() || !id.starts_with(&id_prefix) {
            problems.push(format!(
                "[{}] #{i} id 期望 {id_prefix}NN，实际 {id:?}",
                spec.key
            ));
        } else {
            let n = &id[id_prefix.len()..];
            if n.len() != 2 || !n.chars().all(|c| c.is_ascii_digit()) {
                problems.push(format!(
                    "[{}] #{i} id 序号应为两位数字，实际 {id:?}",
                    spec.key
                ));
            }
        }
        let method = ep.get("method").and_then(|x| x.as_str()).unwrap_or("");
        if !methods.contains(&method) {
            problems.push(format!("[{}] {id} method 非法: {method:?}", spec.key));
        }
        let path = ep.get("path").and_then(|x| x.as_str()).unwrap_or("");
        if !path.starts_with('/') {
            problems.push(format!("[{}] {id} path 应以 / 开头: {path:?}", spec.key));
        }
        let form = ep
            .get("response_form")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        // 域主信封逐端点判定；例外端点（如 VISION-05 原图裸字节，服务端 raw() 实证，
        // VisionEndpoints.java:661-677 + HttpResponseImpl.java:40-44）按白名单改判 Raw。
        let want_form = spec
            .envelope_exceptions
            .iter()
            .find(|(eid, _)| *eid == id)
            .map(|(_, form)| *form)
            .unwrap_or(spec.envelope);
        if form != want_form {
            let basis = if want_form == spec.envelope {
                "04 §2.1 域主信封".to_string()
            } else {
                format!(
                    "04 §2.1 信封例外端点（服务端 raw() 实证，豁免依据 00 §10.5 A2）= {want_form}"
                )
            };
            problems.push(format!(
                "[{}] {id} response_form 期望 {basis}，实际 {form:?}",
                spec.key
            ));
        }
        if ep
            .get("entity_naming")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            problems.push(format!("[{}] {id} entity_naming 不得为空", spec.key));
        }
        match ep.get("error_codes") {
            Some(x) if x.is_array() => {}
            other => problems.push(format!(
                "[{}] {id} error_codes 应为数组，实际 {other:?}",
                spec.key
            )),
        }
        let auth = ep.get("auth").and_then(|x| x.as_str()).unwrap_or("");
        if !["Bearer", "Optional", "None"].contains(&auth) {
            problems.push(format!("[{}] {id} auth 非法: {auth:?}", spec.key));
        }
        let pagination = ep.get("pagination").and_then(|x| x.as_str()).unwrap_or("");
        if !["none", "page", "cursor"].contains(&pagination) {
            problems.push(format!(
                "[{}] {id} pagination 非法: {pagination:?}",
                spec.key
            ));
        }
        let server_ref = ep.get("server_ref").and_then(|x| x.as_str()).unwrap_or("");
        if !is_java_ref(server_ref) {
            problems.push(format!(
                "[{}] {id} server_ref 需为 Xxx.java:行号 形式，实际 {server_ref:?}",
                spec.key
            ));
        }
        // 「旧客户端消费点」= 迁移追溯信息列（用户裁决：不驱动设计）：
        // 填了必须是合法 .rs/.kt file:line 证据；填 — 表示无迁移参考，不影响 status。
        let client_ref = ep
            .get("legacy_client_ref")
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if client_ref != "—" && !is_client_ref(client_ref) {
            problems.push(format!(
                "[{}] {id} legacy_client_ref 需为 .rs/.kt file:line 或 —，实际 {client_ref:?}",
                spec.key
            ));
        }
        // status 语义（功能点驱动）：gap = 功能点需要但服务端契约未提供（04 §1.5
        // 降级矩阵），不是「旧客户端没消费」；diff = 命中 04 §9 差异条目。
        let status = ep.get("status").and_then(|x| x.as_str()).unwrap_or("");
        if !["verified", "diff", "gap"].contains(&status) {
            problems.push(format!("[{}] {id} status 非法: {status:?}", spec.key));
        }
        let diff_ids = ep
            .get("diff_ids")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        if !diff_ids.is_empty() && status != "diff" {
            problems.push(format!("[{}] {id} 有差异编号但状态为 {status}", spec.key));
        }
        if diff_ids.is_empty() && status == "diff" {
            problems.push(format!("[{}] {id} 状态 diff 但无差异编号", spec.key));
        }
        if status == "diff" || status == "gap" {
            diff_or_gap = true;
        }
        match ep.get("sample_status").and_then(|x| x.as_str()) {
            Some("pending-live-capture") => {}
            other => problems.push(format!(
                "[{}] {id} sample_status 期望 pending-live-capture，实际 {other:?}",
                spec.key
            )),
        }
        for field in ["sample_request", "sample_response"] {
            if !ep.get(field).map(|x| x.is_null()).unwrap_or(false) {
                problems.push(format!("[{}] {id} {field} M0 应为 null", spec.key));
            }
        }
        md_pairs_for_check(&mut md_pairs, path, method, spec.key, &mut problems);
    }

    for (p, m) in &md_pairs {
        problems.push(format!(
            "[{}] md 多行（无对应 JSON 端点）: | {p} | {m} |",
            spec.key
        ));
    }

    for bad in ["TODO", "待补", "待定"] {
        if md.contains(bad) || json_text.contains(bad) {
            problems.push(format!("[{}] 文件含占位符 {bad:?}", spec.key));
        }
    }

    if !md.starts_with("# ") {
        problems.push(format!(
            "[{}] 契约盘点.md 首行应为一级标题（MD041）",
            spec.key
        ));
    }
    let header = md
        .lines()
        .find(|l| l.starts_with("|") && COLUMNS.iter().all(|c| l.contains(c)));
    if header.is_none() {
        problems.push(format!("[{}] 契约盘点.md 未找到 12 列表头", spec.key));
    }
    if !md.contains("基线快照-v1.json") {
        problems.push(format!(
            "[{}] md 未声明与基线快照-v1.json 的对应关系",
            spec.key
        ));
    }
    let row_count = md.lines().filter(|l| l.starts_with("| /")).count();
    if row_count != endpoints.len() {
        problems.push(format!(
            "[{}] md 数据行 {} 与 endpoints {} 不一致",
            spec.key,
            row_count,
            endpoints.len()
        ));
    }
    if hard && row_count < spec.min_rows {
        problems.push(format!(
            "[{}] md 数据行 {} < 文档口径下限 {}（{} 门禁）",
            spec.key, row_count, spec.min_rows, spec.gate
        ));
    }
    if diff_or_gap && !md.contains("## 差异明细") {
        problems.push(format!(
            "[{}] 存在 diff/gap 行但 md 无「## 差异明细」节",
            spec.key
        ));
    }

    problems
}

/// 将 JSON 端点与 md 数据行做 (path, method) 配对核对；md_pairs 边收集边消费，
/// 最终遗留未配对行即「md 多行/缺行」证据。
fn md_pairs_for_check(
    md_pairs: &mut Vec<(String, String)>,
    path: &str,
    method: &str,
    key: &str,
    problems: &mut Vec<String>,
) {
    if path.is_empty() {
        return;
    }
    let want = (path.to_string(), method.to_string());
    if let Some(pos) = md_pairs.iter().position(|p| *p == want) {
        md_pairs.swap_remove(pos);
    } else {
        problems.push(format!("[{}] md 缺行: | {path} | {method} |", key));
    }
}

#[test]
fn s15_m0_batches_archived() {
    let root = repo_root();
    let mut problems: Vec<String> = Vec::new();
    for spec in DOMAINS.iter().filter(|d| d.gate == "M0") {
        let (md_path, json_path) = domain_paths(&root, spec);
        let md_exists = md_path.exists();
        let json_exists = json_path.exists();
        if !md_exists {
            problems.push(format!("[{}] 缺少 {}", spec.key, md_path.display()));
        }
        if !json_exists {
            problems.push(format!("[{}] 缺少 {}", spec.key, json_path.display()));
        }
        if md_exists && json_exists {
            let md = read_md_family(md_path.parent().unwrap());
            let json = std::fs::read_to_string(&json_path)
                .unwrap_or_else(|e| panic!("读取 {} 失败: {e}", json_path.display()));
            problems.extend(validate_domain(spec, &md, &json, true));
        }
    }
    assert!(
        problems.is_empty(),
        "S1.5 门禁未过（M0 出口硬条件，auth/media/lobby/office/learn 五批必须归档）：\n{}",
        problems.join("\n")
    );
}

#[test]
fn s15_later_batches_schema_if_landed() {
    let root = repo_root();
    let mut problems: Vec<String> = Vec::new();
    for spec in DOMAINS.iter().filter(|d| d.gate != "M0") {
        let (md_path, json_path) = domain_paths(&root, spec);
        let md_exists = md_path.exists();
        let json_exists = json_path.exists();
        if md_exists != json_exists {
            problems.push(format!(
                "[{}] 单边落盘：契约盘点.md={md_exists} 基线快照-v1.json={json_exists}",
                spec.key
            ));
            continue;
        }
        if md_exists && json_exists {
            let md = read_md_family(md_path.parent().unwrap());
            let json = std::fs::read_to_string(&json_path)
                .unwrap_or_else(|e| panic!("读取 {} 失败: {e}", json_path.display()));
            problems.extend(validate_domain(spec, &md, &json, false));
        }
    }
    assert!(
        problems.is_empty(),
        "S1.5 预留批次（vision/music/book/files）schema 不合规：\n{}",
        problems.join("\n")
    );
}
