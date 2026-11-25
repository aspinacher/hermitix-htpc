//! 极小 TOML 解析器（零外部依赖）。
//!
//! 只解析门禁需要的三类内容：
//! 1. `[package]` 下的 `name`；
//! 2. `[dependencies]` 下的依赖名与可选 `path` / `optional`（含 `{ path = "...", optional = true }` 行内表）；
//! 3. `[features]` 下的特性名。
//!
//! 容错策略：注释行、空行、点号键（如 `version.workspace = true`）直接跳过；
//! 未识别的节（如 `[profile.release]`、`[workspace.package]`）整体忽略。
//! 解析失败不 panic：坏行静默跳过，由调用方用「是否拿到 name」判定可用性。

/// 一条依赖条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    /// 依赖条目名；path 依赖即目标 crate 的包名。
    pub name: String,
    /// `path = "..."` 的值；`None` 表示 registry（版本）依赖。
    pub path: Option<String>,
    /// 是否声明 `optional = true`。
    pub optional: bool,
}

impl Dep {
    /// 是否为 path（工作区内）依赖。
    pub fn is_path(&self) -> bool {
        self.path.is_some()
    }

    /// path 依赖的目标路径文本（无 path 时返回 None）。
    pub fn path_target(&self) -> Option<&str> {
        self.path.as_deref()
    }
}

/// 清单解析视图（门禁断言所需的全部信息）。
#[derive(Debug, Clone, Default)]
pub struct ManifestView {
    pub package_name: Option<String>,
    pub deps: Vec<Dep>,
    pub features: Vec<String>,
}

/// 当前所处的节。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Package,
    Dependencies,
    Features,
    Other,
}

/// 去掉行内注释：`#` 位于引号外时截断。
fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

/// 拆分 `key = value`；键为空或含点号（如 `version.workspace`）时返回 None。
fn split_kv(line: &str) -> Option<(String, String)> {
    let mut in_str = false;
    let mut eq = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '=' if !in_str => {
                eq = Some(i);
                break;
            }
            _ => {}
        }
    }
    let eq = eq?;
    let key = line[..eq].trim().to_string();
    if key.is_empty() || key.contains('.') {
        return None;
    }
    Some((key, line[eq + 1..].trim().to_string()))
}

/// 去掉字符串值外层引号。
fn unquote(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    }
}

/// 行内表 `{ ... }` 是否已括号配平（支持跨行累积）。
fn braces_closed(text: &str) -> bool {
    let mut depth = 0i32;
    let mut in_str = false;
    for c in text.chars() {
        match c {
            '"' => in_str = !in_str,
            '{' if !in_str => depth += 1,
            '}' if !in_str => depth -= 1,
            _ => {}
        }
    }
    depth <= 0
}

/// 按顶层逗号切分（引号与 `[]`/`{}` 内的逗号不切）。
fn split_top_level_commas(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut depth = 0i32;
    for c in text.chars() {
        match c {
            '"' => {
                in_str = !in_str;
                cur.push(c);
            }
            '[' | '{' if !in_str => {
                depth += 1;
                cur.push(c);
            }
            ']' | '}' if !in_str => {
                depth -= 1;
                cur.push(c);
            }
            ',' if !in_str && depth == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// 用已累积的行内表文本生成 Dep。
fn finalize_dep(name: &str, body: &str) -> Dep {
    let inner = body.trim();
    let inner = inner
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(inner);
    let mut dep = Dep {
        name: name.to_string(),
        path: None,
        optional: false,
    };
    for part in split_top_level_commas(inner) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((k, val)) = split_kv(part) {
            match k.as_str() {
                "path" => dep.path = Some(unquote(&val)),
                "optional" => dep.optional = val.trim() == "true",
                _ => {}
            }
        }
    }
    dep
}

/// 收尾一个 `[dependencies.<name>]` 子表。
fn flush_sub(sub: &mut Option<(String, Option<String>, bool)>, out: &mut ManifestView) {
    if let Some((name, path, optional)) = sub.take() {
        out.deps.push(Dep {
            name,
            path,
            optional,
        });
    }
}

/// 解析清单文本。
pub fn parse_manifest(text: &str) -> ManifestView {
    let mut out = ManifestView::default();
    let mut section = Section::Other;
    // `[dependencies.<name>]` 子表累积状态：(name, path, optional)。
    let mut sub: Option<(String, Option<String>, bool)> = None;
    // `[dependencies]` 中跨行行内表累积状态：(name, 已累积文本)。
    let mut pending: Option<(String, String)> = None;

    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }

        if let Some(table) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            flush_sub(&mut sub, &mut out);
            pending = None;
            let table = table.trim();
            section = match table {
                "package" => Section::Package,
                "dependencies" => Section::Dependencies,
                "features" => Section::Features,
                _ => {
                    if let Some(rest) = table.strip_prefix("dependencies.") {
                        let name = unquote(rest.trim());
                        if !name.is_empty() && !name.contains('.') {
                            sub = Some((name, None, false));
                        }
                    }
                    Section::Other
                }
            };
            continue;
        }

        if let Some((_name, path, optional)) = sub.as_mut() {
            if let Some((k, val)) = split_kv(line) {
                match k.as_str() {
                    "path" => *path = Some(unquote(&val)),
                    "optional" => *optional = val.trim() == "true",
                    _ => {}
                }
            }
            continue;
        }

        match section {
            Section::Package => {
                if let Some((k, val)) = split_kv(line) {
                    if k == "name" {
                        out.package_name = Some(unquote(&val));
                    }
                }
            }
            Section::Dependencies => {
                if let Some((name, body)) = pending.as_mut() {
                    body.push(' ');
                    body.push_str(line);
                    if braces_closed(body) {
                        out.deps.push(finalize_dep(name, body));
                        pending = None;
                    }
                    continue;
                }
                if let Some((k, val)) = split_kv(line) {
                    if val.starts_with('{') && !braces_closed(&val) {
                        pending = Some((k, val));
                    } else {
                        out.deps.push(finalize_dep(&k, &val));
                    }
                }
            }
            Section::Features => {
                if let Some((k, _)) = split_kv(line) {
                    out.features.push(k);
                }
            }
            Section::Other => {}
        }
    }

    if let Some((name, body)) = pending {
        out.deps.push(finalize_dep(&name, &body));
    }
    flush_sub(&mut sub, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_package_name_and_features() {
        let text = "[package]\nname = \"demo\"\nversion.workspace = true\n\n[features]\n# 注释行\nmedia = []\nvision = [\"dep:x\"]\n";
        let view = parse_manifest(text);
        assert_eq!(view.package_name.as_deref(), Some("demo"));
        assert_eq!(
            view.features,
            vec!["media".to_string(), "vision".to_string()]
        );
        assert!(view.deps.is_empty());
    }

    #[test]
    fn parses_inline_table_path_and_optional() {
        let text = "[dependencies]\nhermitix-core = { path = \"../crates/hermitix-core\" }\nserde = { version = \"1\", features = [\"derive\"] }\nfoo = { path = \"../x\", optional = true }\n";
        let view = parse_manifest(text);
        assert_eq!(view.deps.len(), 3);
        let core = &view.deps[0];
        assert_eq!(core.name, "hermitix-core");
        assert!(core.is_path());
        assert_eq!(core.path_target(), Some("../crates/hermitix-core"));
        assert!(!core.optional);
        let serde = &view.deps[1];
        assert!(!serde.is_path());
        assert!(!serde.optional);
        let foo = &view.deps[2];
        assert!(foo.is_path());
        assert!(foo.optional);
    }

    #[test]
    fn parses_multiline_inline_table_and_subtable() {
        let text = "[dependencies]\nbar = {\n  path = \"../y\",\n  optional = true,\n}\n\n[dependencies.extra]\npath = \"../z\"\noptional = true\n\n[dependencies.other]\nversion = \"1\"\n";
        let view = parse_manifest(text);
        assert_eq!(view.deps.len(), 3);
        assert_eq!(view.deps[0].name, "bar");
        assert_eq!(view.deps[0].path_target(), Some("../y"));
        assert!(view.deps[0].optional);
        assert_eq!(view.deps[1].name, "extra");
        assert_eq!(view.deps[1].path_target(), Some("../z"));
        assert!(view.deps[1].optional);
        assert_eq!(view.deps[2].name, "other");
        assert!(!view.deps[2].is_path());
        assert!(!view.deps[2].optional);
    }

    #[test]
    fn skips_dotted_keys_and_unknown_sections() {
        let text = "[workspace.package]\nversion = \"0.1.0\"\n\n[package]\nname = \"demo\"\n\n[dependencies]\nversion.workspace = true\nfoo.version = \"1\"\n\n[profile.dev]\nopt-level = 0\n\n[features]\nheadless = []\n";
        let view = parse_manifest(text);
        assert_eq!(view.package_name.as_deref(), Some("demo"));
        assert!(view.deps.is_empty(), "点号键不应成为依赖：{:?}", view.deps);
        assert_eq!(view.features, vec!["headless".to_string()]);
    }

    #[test]
    fn tolerates_comments_and_hash_inside_strings() {
        let text = "[package]\nname = \"demo\" # 尾注释\ndescription = \"has # hash\"\n\n[dependencies]\nfoo = \"1\" # registry\n";
        let view = parse_manifest(text);
        assert_eq!(view.package_name.as_deref(), Some("demo"));
        assert_eq!(view.deps.len(), 1);
        assert_eq!(view.deps[0].name, "foo");
        assert!(!view.deps[0].is_path());
    }
}
