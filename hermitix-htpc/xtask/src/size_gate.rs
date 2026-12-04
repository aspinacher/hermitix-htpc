//! xtask size-gate：体积门禁（PKG-01 / 06 §PQ6）。
//!
//! 数据源 = scripts/packaging/size-gate.toml（禁把清单/上限硬编码进代码）。
//! 判据（06 §PQ6 / PKG-01）：
//! 1. 安装目录体积 ≤ 渠道上限（install_dir_mb）；
//! 2. MSI 压缩后体积 ≤ 渠道上限（msi_mb）；
//! 3. 装机目录白名额外文件 = 0（合法文件 = DLL 清单 ∪ payload_files ∪ share 目录白名单）；
//! 4. DLL 全枚举：bundled 缺失即红（装机必备）、system 装进装机目录即红（装机自带）、
//!    optional 可缺失不禁装。
//!
//! 超标处置序（06 §PQ6）：release-lto → locale/icon 再裁 → 渠道降级 → 人工裁决；
//! **禁止悄悄扩限**。门禁只认配置回填（M1/M2/M4 实测校准），回填须留变更记录。
//!
//! 结构：load_config（TOML 子集解析）→ scan_dir（IO）→ evaluate（纯函数判据）
//! → render（人读报告）/ append_report（JSONL 趋势，06 §7.2 体积趋势口径）。

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

/// 装机目录体积单位（MiB，与 release.sh 的 1048576 口径一致）。
const BYTES_PER_MB: u64 = 1024 * 1024;

/// DLL 枚举来源分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DllOrigin {
    /// 装机必备：缺失即红。
    Bundled,
    /// 系统自带：装进装机目录即红。
    System,
    /// 可选：可缺失、不禁装。
    Optional,
}

impl DllOrigin {
    /// 解析 origin 字符串；未识别即解析失败（禁静默默认）。
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "bundled" => Ok(Self::Bundled),
            "system" => Ok(Self::System),
            "optional" => Ok(Self::Optional),
            other => Err(format!(
                "未知 DLL origin：{}（合法值 bundled/system/optional）",
                other
            )),
        }
    }
}

/// 一条 DLL 枚举项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DllEntry {
    /// DLL 文件名（大小写不敏感比较，Windows 语义）。
    pub name: String,
    /// 来源分类。
    pub origin: DllOrigin,
}

/// 一个渠道的体积上限行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelLimits {
    /// 安装目录上限（MiB）。
    pub install_dir_mb: u64,
    /// MSI 压缩后上限（MiB）。
    pub msi_mb: u64,
}

/// size-gate 配置（scripts/packaging/size-gate.toml 的结构化视图）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateConfig {
    /// 渠道上限表：minimal / standard / full（键 = 渠道名）。
    pub channels: BTreeMap<String, ChannelLimits>,
    /// 非 DLL 装机载荷白名单（顶层文件名）。
    pub payload_files: Vec<String>,
    /// share 目录瘦身白名单（相对装机目录的路径前缀）。
    pub share_whitelist: Vec<String>,
    /// DLL 全枚举清单。
    pub dlls: Vec<DllEntry>,
}

impl GateConfig {
    /// 按文件名（小写）查枚举项。
    pub fn dll_by_name(&self, name: &str) -> Option<&DllEntry> {
        let key = name.to_ascii_lowercase();
        self.dlls
            .iter()
            .find(|d| d.name.to_ascii_lowercase() == key)
    }
}

/// 一个待判文件（相对装机目录、正斜杠分隔）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    /// 相对路径（share/icons/hicolor/... 形态）。
    pub rel_path: String,
    /// 字节数。
    pub bytes: u64,
}

impl FileStat {
    /// 文件名（末段）。
    pub fn basename(&self) -> &str {
        match self.rel_path.rsplit('/').next() {
            Some(s) => s,
            None => self.rel_path.as_str(),
        }
    }

    /// 是否 DLL（扩展名判据，大小写不敏感）。
    pub fn is_dll(&self) -> bool {
        self.basename().to_ascii_lowercase().ends_with(".dll")
    }

    /// 是否位于 share 子树。
    pub fn under_share(&self) -> bool {
        self.rel_path == "share" || self.rel_path.starts_with("share/")
    }
}

/// 违例项（人读报告一行一项）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// 白名额外文件（装机 0 容忍）。
    UnknownFile { path: String },
    /// 装机必备 DLL 缺失。
    MissingBundledDll { name: String },
    /// 系统 DLL 混入装机目录。
    SystemDllInstalled { name: String },
    /// 安装目录超上限。
    InstallDirOverLimit { actual_mb: String, limit_mb: u64 },
    /// MSI 超上限。
    MsiOverLimit { actual_mb: String, limit_mb: u64 },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFile { path } => write!(
                f,
                "白名额外文件：{}（合法文件 = DLL 清单 ∪ payload_files ∪ share 目录白名单）",
                path
            ),
            Self::MissingBundledDll { name } => {
                write!(f, "装机必备 DLL 缺失：{}（bundled 缺失即红）", name)
            }
            Self::SystemDllInstalled { name } => {
                write!(f, "system DLL 禁入装机目录：{}（装机自带）", name)
            }
            Self::InstallDirOverLimit {
                actual_mb,
                limit_mb,
            } => write!(f, "安装目录 {}MB > 上限 {}MB", actual_mb, limit_mb),
            Self::MsiOverLimit {
                actual_mb,
                limit_mb,
            } => {
                write!(f, "MSI {}MB > 上限 {}MB", actual_mb, limit_mb)
            }
        }
    }
}

/// 一次判定的结果（报告与趋势 JSONL 的共同数据源）。
#[derive(Debug, Clone)]
pub struct GateOutcome {
    /// 渠道名。
    pub channel: String,
    /// 生效上限行。
    pub limits: ChannelLimits,
    /// 安装目录总字节。
    pub install_bytes: u64,
    /// MSI 字节（None = 本次未校验）。
    pub msi_bytes: Option<u64>,
    /// 违例清单（空 = PASS）。
    pub violations: Vec<Violation>,
    /// 在场 bundled DLL 数。
    pub bundled_present: usize,
    /// bundled 清单总数（与 violations 同源，防报告与判据漂移）。
    pub bundled_total: usize,
    /// 在场 payload 文件数。
    pub payload_present: usize,
    /// payload 清单总数。
    pub payload_total: usize,
}

impl GateOutcome {
    /// 是否全绿。
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }

    /// 安装目录体积（MiB，一位小数）。
    pub fn install_mb(&self) -> f64 {
        round1(self.install_bytes as f64 / BYTES_PER_MB as f64)
    }

    /// MSI 体积（MiB，一位小数）；未提供返回 None。
    pub fn msi_mb(&self) -> Option<f64> {
        self.msi_bytes
            .map(|b| round1(b as f64 / BYTES_PER_MB as f64))
    }
}

/// 保留一位小数（避免 42.700000000000003 形态进报告）。
fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// 纯函数求值：判据全部在此，IO（扫描 / 读配置）在外层。
///
/// 形参：
/// - cfg 配置视图；
/// - channel 渠道名（必须存在于 cfg.channels）；
/// - files 装机目录文件集（相对路径 + 字节数）；
/// - msi_bytes MSI 字节（None = 本次不校验 MSI 上限）。
pub fn evaluate(
    cfg: &GateConfig,
    channel: &str,
    files: &[FileStat],
    msi_bytes: Option<u64>,
) -> Result<GateOutcome, String> {
    let limits = match cfg.channels.get(channel) {
        Some(l) => l.clone(),
        None => {
            let avail: Vec<&str> = cfg.channels.keys().map(String::as_str).collect();
            return Err(format!(
                "未知渠道：{}（配置内可用渠道：{}）",
                channel,
                avail.join(", ")
            ));
        }
    };

    let mut violations: Vec<Violation> = Vec::new();
    let install_bytes: u64 = files.iter().map(|f| f.bytes).sum();

    // ① 体积上限
    let install_mb = install_bytes as f64 / BYTES_PER_MB as f64;
    if install_mb > limits.install_dir_mb as f64 {
        violations.push(Violation::InstallDirOverLimit {
            actual_mb: fmt_mb(round1(install_mb)),
            limit_mb: limits.install_dir_mb,
        });
    }
    if let Some(b) = msi_bytes {
        let msi_mb = b as f64 / BYTES_PER_MB as f64;
        if msi_mb > limits.msi_mb as f64 {
            violations.push(Violation::MsiOverLimit {
                actual_mb: fmt_mb(round1(msi_mb)),
                limit_mb: limits.msi_mb,
            });
        }
    }

    // ② 逐文件分类（白名额外 = 0，兼收 system 混入检出）
    for f in files {
        if f.is_dll() {
            match cfg.dll_by_name(f.basename()) {
                Some(entry) => {
                    if entry.origin == DllOrigin::System {
                        violations.push(Violation::SystemDllInstalled {
                            name: entry.name.clone(),
                        });
                    }
                }
                None => violations.push(Violation::UnknownFile {
                    path: f.rel_path.clone(),
                }),
            }
            continue;
        }
        if f.under_share() {
            let ok = cfg.share_whitelist.iter().any(|w| {
                let prefix = format!("{}/", w.trim_end_matches('/'));
                f.rel_path.starts_with(&prefix)
            });
            if !ok {
                violations.push(Violation::UnknownFile {
                    path: f.rel_path.clone(),
                });
            }
            continue;
        }
        // payload 白名单仅认顶层文件（子目录副本不算装机载荷）。
        let payload_top = !f.rel_path.contains('/')
            && cfg
                .payload_files
                .iter()
                .any(|p| p.eq_ignore_ascii_case(f.basename()));
        if payload_top {
            continue;
        }
        violations.push(Violation::UnknownFile {
            path: f.rel_path.clone(),
        });
    }

    // ③ bundled 全枚举：在场核对（缺失即红）
    let mut bundled_present = 0usize;
    let bundled_list: Vec<&DllEntry> = cfg
        .dlls
        .iter()
        .filter(|d| d.origin == DllOrigin::Bundled)
        .collect();
    for entry in &bundled_list {
        let present = files
            .iter()
            .any(|f| f.is_dll() && f.basename().eq_ignore_ascii_case(&entry.name));
        if present {
            bundled_present += 1;
        } else {
            violations.push(Violation::MissingBundledDll {
                name: entry.name.clone(),
            });
        }
    }

    let payload_present = cfg
        .payload_files
        .iter()
        .filter(|p| {
            files
                .iter()
                .any(|f| !f.rel_path.contains('/') && f.basename().eq_ignore_ascii_case(p))
        })
        .count();

    Ok(GateOutcome {
        channel: channel.to_string(),
        limits,
        install_bytes,
        msi_bytes,
        violations,
        bundled_present,
        bundled_total: bundled_list.len(),
        payload_present,
        payload_total: cfg.payload_files.len(),
    })
}

/// MiB 数值格式化（一位小数，禁浮点噪声）。
fn fmt_mb(v: f64) -> String {
    format!("{:.1}", v)
}

/// 递归扫描装机目录，返回文件集（分隔符归一为正斜杠）。
pub fn scan_dir(root: &Path) -> io::Result<Vec<FileStat>> {
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<FileStat>) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.is_dir() {
            walk(root, &path, out)?;
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let rel = match path.strip_prefix(root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let rel_path = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        out.push(FileStat {
            rel_path,
            bytes: meta.len(),
        });
    }
    Ok(())
}

/// 合并一个运行时 DLL 目录的顶层 .dll（build_msi 捆绑语义：扁平进装机目录）。
pub fn scan_runtime_dlls(dir: &Path) -> io::Result<Vec<FileStat>> {
    let mut out = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if !meta.is_file() {
            continue;
        }
        let name = match path.file_name().map(|s| s.to_string_lossy().into_owned()) {
            Some(n) => n,
            None => continue,
        };
        if !name.to_ascii_lowercase().ends_with(".dll") {
            continue;
        }
        out.push(FileStat {
            rel_path: name,
            bytes: meta.len(),
        });
    }
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(out)
}

/// 人读报告（与 conflicts/doctor 同风格：一行一判据，末行总判）。
pub fn render(outcome: &GateOutcome) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "xtask size-gate — 渠道 {}（安装目录 ≤{}MB / MSI ≤{}MB）",
        outcome.channel, outcome.limits.install_dir_mb, outcome.limits.msi_mb
    ));

    match outcome.msi_bytes {
        Some(_) => lines.push(format!(
            "[OK] MSI {}MB / 上限 {}MB",
            outcome
                .msi_mb()
                .map(fmt_mb)
                .unwrap_or_else(|| "0.0".to_string()),
            outcome.limits.msi_mb
        )),
        None => lines.push(
            "[WARN] MSI 未提供（--msi 缺省）：本次不校验 MSI 上限；正式发版必须提供".to_string(),
        ),
    }

    lines.push(format!(
        "[OK] 安装目录 {}MB / 上限 {}MB",
        fmt_mb(outcome.install_mb()),
        outcome.limits.install_dir_mb
    ));
    lines.push(format!(
        "[OK] 装机必备 DLL 在场 {}/{}",
        outcome.bundled_present, outcome.bundled_total
    ));
    lines.push(format!(
        "[OK] payload 文件在场 {}/{}",
        outcome.payload_present, outcome.payload_total
    ));

    for v in &outcome.violations {
        lines.push(format!("[FAIL] {}", v));
    }

    lines.push(format!(
        "结果：{}（{} 项违例）",
        if outcome.passed() { "PASS" } else { "FAIL" },
        outcome.violations.len()
    ));
    lines.join("\n")
}

/// 追加一行 JSONL 趋势记录（06 §7.2：每次 release + 每日；一行一跑次）。
pub fn append_report(path: &Path, outcome: &GateOutcome, version: Option<&str>) -> io::Result<()> {
    let record = render_jsonl(outcome, version);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(record.as_bytes())?;
    file.write_all(b"\n")?;
    Ok(())
}

/// 构造一行 JSONL（零依赖手写；字段名固定，禁随意增删）。
fn render_jsonl(outcome: &GateOutcome, version: Option<&str>) -> String {
    let msi = match outcome.msi_mb() {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    };
    format!(
        "{{\"ts\":{},\"version\":{},\"channel\":\"{}\",\"install_mb\":{},\"msi_mb\":{},\"dll_bundled_present\":{},\"violations\":{},\"passed\":{}}}",
        json_string_opt(Some(&now_epoch_secs().to_string())),
        json_string_opt(version),
        outcome.channel,
        fmt_mb(outcome.install_mb()),
        msi,
        outcome.bundled_present,
        outcome.violations.len(),
        outcome.passed()
    )
}

/// Option<&str> 序列化为 JSON 字符串或 null。
fn json_string_opt(v: Option<&str>) -> String {
    match v {
        Some(s) => format!("\"{}\"", json_escape(s)),
        None => "null".to_string(),
    }
}

/// 最小 JSON 字符串转义（引号 / 反斜杠 / 控制字符）。
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push('\\');
                out.push('u');
                out.push_str(&format!("{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// 距 UNIX 纪元秒数（禁引 chrono；趋势排序用）。
fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// —— TOML 子集解析（size-gate.toml 专用；比 manifest.rs 的 package 视图宽一档：
//    节 / 整型 / 字符串数组 / 数组表。坏行一律显式报错，禁静默跳过。） ——

/// 解析中的「当前表」。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cursor {
    /// 顶层（payload_files / share_whitelist）。
    Top,
    /// [channels.<name>]。
    Channel(String),
    /// [[dlls]] 数组表的当前元素。
    Dlls,
}

/// 去掉行内注释（# 位于引号外时截断）。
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

/// 去 TOML 字符串引号；失败显式报错。
fn unquote(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        return Ok(t[1..t.len() - 1].to_string());
    }
    Err(format!("非法 TOML 字符串：{}", t))
}

/// 解析整型；失败显式报错。
fn parse_u64(s: &str) -> Result<u64, String> {
    s.trim()
        .parse::<u64>()
        .map_err(|e| format!("非法整型 {}：{}", s.trim(), e))
}

/// 拆分 key = value（引号外的第一个 =）。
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
    if key.is_empty() {
        return None;
    }
    Some((key, line[eq + 1..].trim().to_string()))
}

/// 收集跨行字符串数组（[ 开头，按行累积直到 ]；容许尾逗号与空行）。
fn collect_string_array(
    lines: &[&str],
    idx: &mut usize,
    first_fragment: &str,
) -> Result<Vec<String>, String> {
    let mut buf = String::new();
    buf.push_str(first_fragment);
    // 进入时 idx 已被外层循环推进到「数组首行」；逐行消费并后移，
    // 闭合行消费完毕后 idx 自然停在数组之后（外层循环不会把孤立 ] 当配置行）。
    while !buf.contains(']') {
        match lines.get(*idx) {
            Some(l) => {
                buf.push(' ');
                buf.push_str(strip_comment(l));
                *idx += 1;
            }
            None => return Err("字符串数组未闭合（缺 ]）".to_string()),
        }
    }
    let inner = match buf.split_once('[') {
        Some((_, rest)) => match rest.rsplit_once(']') {
            Some((inner, _)) => inner,
            None => return Err("字符串数组未闭合（缺 ]）".to_string()),
        },
        None => return Err(format!("非法数组头：{}", buf)),
    };
    let mut out = Vec::new();
    for item in inner.split(',') {
        let t = item.trim();
        if t.is_empty() {
            continue;
        }
        out.push(unquote(t)?);
    }
    Ok(out)
}

/// 加载并解析 size-gate.toml。
pub fn load_config(path: &Path) -> Result<GateConfig, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("读取配置失败 {}：{}", path.display(), e))?;
    parse_config(&text)
}

/// 解析配置文本（纯函数，单测直喂）。
pub fn parse_config(text: &str) -> Result<GateConfig, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut cfg = GateConfig {
        channels: BTreeMap::new(),
        payload_files: Vec::new(),
        share_whitelist: Vec::new(),
        dlls: Vec::new(),
    };
    let mut cursor = Cursor::Top;
    let mut idx = 0usize;
    while idx < lines.len() {
        let raw = strip_comment(lines[idx]).trim();
        idx += 1;
        if raw.is_empty() {
            continue;
        }
        // 表头
        if raw.starts_with("[[") {
            let inner = raw.trim_start_matches("[[").trim_end_matches("]]").trim();
            match inner {
                "dlls" => {
                    cursor = Cursor::Dlls;
                    cfg.dlls.push(DllEntry {
                        name: String::new(),
                        origin: DllOrigin::Optional,
                    });
                }
                other => return Err(format!("未知数组表 [[{}]]（本配置仅支持 [[dlls]]）", other)),
            }
            continue;
        }
        if raw.starts_with('[') {
            let inner = raw.trim_start_matches('[').trim_end_matches(']').trim();
            match inner.split_once('.') {
                Some(("channels", name)) => {
                    // 渠道键容许裸键（channels.minimal）与引号键（channels."minimal"）两态。
                    let ch = if name.trim_start().starts_with('"') {
                        unquote(name)?
                    } else {
                        name.trim().to_string()
                    };
                    let limits = cfg.channels.entry(ch.clone()).or_insert(ChannelLimits {
                        install_dir_mb: 0,
                        msi_mb: 0,
                    });
                    let _ = limits;
                    cursor = Cursor::Channel(ch);
                }
                _ => {
                    return Err(format!(
                        "未知表 [{}]（本配置仅支持 [channels.<name>]）",
                        inner
                    ))
                }
            }
            continue;
        }
        // key = value
        let (key, value) = match split_kv(raw) {
            Some(kv) => kv,
            None => return Err(format!("非法配置行：{}", raw)),
        };
        // 已知顶层键在任何光标位置都回归顶层：size-gate.toml 的书写顺序把顶层数组
        // （payload_files / share_whitelist）置于渠道表之后，严格 TOML 语义下会归入
        // 最后一张表；本子集解析器按已知键名路由（偏离点特此记录，禁悄悄泛化）。
        let effective = if matches!(key.as_str(), "payload_files" | "share_whitelist") {
            Cursor::Top
        } else {
            cursor.clone()
        };
        match effective {
            Cursor::Dlls => {
                let last = match cfg.dlls.last_mut() {
                    Some(d) => d,
                    None => return Err("[[dlls]] 键出现在数组表之外".to_string()),
                };
                match key.as_str() {
                    "name" => last.name = unquote(&value)?,
                    "origin" => last.origin = DllOrigin::parse(&unquote(&value)?)?,
                    other => return Err(format!("未知 [[dlls]] 键：{}", other)),
                }
            }
            Cursor::Channel(ch) => {
                let limits = match cfg.channels.get_mut(&ch) {
                    Some(l) => l,
                    None => return Err(format!("渠道 {} 未声明", ch)),
                };
                match key.as_str() {
                    "install_dir_mb" => limits.install_dir_mb = parse_u64(&value)?,
                    "msi_mb" => limits.msi_mb = parse_u64(&value)?,
                    other => return Err(format!("未知 [channels.{}] 键：{}", ch, other)),
                }
            }
            Cursor::Top => match key.as_str() {
                "payload_files" => {
                    if value.starts_with('[') {
                        cfg.payload_files = collect_string_array(&lines, &mut idx, &value)?;
                    } else {
                        return Err("payload_files 必须是字符串数组".to_string());
                    }
                }
                "share_whitelist" => {
                    if value.starts_with('[') {
                        cfg.share_whitelist = collect_string_array(&lines, &mut idx, &value)?;
                    } else {
                        return Err("share_whitelist 必须是字符串数组".to_string());
                    }
                }
                other => return Err(format!("未知顶层键：{}", other)),
            },
        }
    }

    // 收口校验：禁空清单进场（空配置会让门禁静默放行）。
    if cfg.channels.is_empty() {
        return Err("配置无任何 [channels.<name>] 行".to_string());
    }
    if cfg.dlls.is_empty() {
        return Err("配置无任何 [[dlls]] 行".to_string());
    }
    for (ch, limits) in &cfg.channels {
        if limits.install_dir_mb == 0 || limits.msi_mb == 0 {
            return Err(format!("渠道 {} 上限为 0（禁以此放行）", ch));
        }
    }
    for d in &cfg.dlls {
        if d.name.is_empty() {
            return Err("[[dlls]] 存在缺 name 的条目".to_string());
        }
    }
    if cfg.payload_files.is_empty() {
        return Err("payload_files 为空".to_string());
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 最小合法配置（单测基准；与 scripts/packaging/size-gate.toml 同构）。
    fn sample_config() -> String {
        let mut s = String::new();
        s.push_str("[channels.minimal]\n");
        s.push_str("install_dir_mb = 55\n");
        s.push_str("msi_mb = 30\n\n");
        s.push_str("[channels.standard]\n");
        s.push_str("install_dir_mb = 60\n");
        s.push_str("msi_mb = 28\n\n");
        s.push_str(
            "payload_files = [\"hermitix-app.exe\", \"LICENSE\", \"config.example.toml\"]\n\n",
        );
        s.push_str("share_whitelist = [\n");
        s.push_str("    \"share/glib-2.0/schemas\",\n");
        s.push_str("    \"share/icons/Adwaita\",\n");
        s.push_str("]\n\n");
        s.push_str("[[dlls]]\n");
        s.push_str("name = \"gtk-4-1.dll\"\n");
        s.push_str("origin = \"bundled\"\n\n");
        s.push_str("[[dlls]]\n");
        s.push_str("name = \"VCRUNTIME140.dll\"\n");
        s.push_str("origin = \"system\"\n\n");
        s.push_str("[[dlls]]\n");
        s.push_str("name = \"zlib1.dll\"\n");
        s.push_str("origin = \"bundled\"\n");
        s
    }

    fn stat(rel: &str, bytes: u64) -> FileStat {
        FileStat {
            rel_path: rel.to_string(),
            bytes,
        }
    }

    /// 便当目录：xtask 自身 target/tmp 下（禁 C 盘临时目录，R8 同口径）。
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("tmp")
            .join("size-gate-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch");
        dir
    }

    /// ① 配置解析：渠道 / 数组表 / 顶层数组 / 跨行数组全解析。
    #[test]
    fn parse_config_reads_all_sections() {
        let cfg = parse_config(&sample_config()).expect("配置应可解析");
        assert_eq!(cfg.channels.len(), 2);
        assert_eq!(cfg.channels["minimal"].install_dir_mb, 55);
        assert_eq!(cfg.channels["standard"].msi_mb, 28);
        assert_eq!(cfg.payload_files.len(), 3);
        assert_eq!(cfg.share_whitelist.len(), 2);
        assert_eq!(cfg.dlls.len(), 3);
        let gtk = cfg.dll_by_name("GTK-4-1.DLL").expect("大小写不敏感");
        assert_eq!(gtk.origin, DllOrigin::Bundled);
    }

    /// ② 配置解析：未知 origin / 空清单 / 零上限显式失败。
    #[test]
    fn parse_config_rejects_bad_shapes() {
        let bad_origin = sample_config().replace("origin = \"bundled\"", "origin = \"sidecar\"");
        assert!(parse_config(&bad_origin).is_err(), "未知 origin 应报错");
        let no_dll = sample_config().replace("[[dlls]]", "# [[dlls]]");
        assert!(parse_config(&no_dll).is_err(), "无 DLL 清单应报错");
        let zero = sample_config().replace("install_dir_mb = 55", "install_dir_mb = 0");
        assert!(parse_config(&zero).is_err(), "零上限应报错（禁以此放行）");
    }

    /// ③ evaluate：合规装机集零违例（exe + 全 bundled + system 不在场 + payload + share 白名单）。
    #[test]
    fn evaluate_clean_bundle_has_no_violations() {
        let cfg = parse_config(&sample_config()).expect("cfg");
        let files = vec![
            stat("hermitix-app.exe", 7 * BYTES_PER_MB),
            stat("gtk-4-1.dll", 11 * BYTES_PER_MB),
            stat("zlib1.dll", 96 * 1024),
            stat("LICENSE", 1024),
            stat("config.example.toml", 1024),
            stat("share/glib-2.0/schemas/gschemas.compiled", 1024),
        ];
        let out = evaluate(&cfg, "minimal", &files, Some(20 * BYTES_PER_MB)).expect("渠道应存在");
        assert!(out.passed(), "合规集应 PASS：{:?}", out.violations);
        assert_eq!(out.bundled_present, 2);
        assert_eq!(out.bundled_total, 2);
        assert_eq!(out.payload_present, 3);
        assert_eq!(out.install_mb(), 18.1);
    }

    /// ④ evaluate：违例矩阵（缺 bundled / system 混入 / 白名额外 / share 越界 / 双超限）。
    #[test]
    fn evaluate_violation_matrix() {
        let cfg = parse_config(&sample_config()).expect("cfg");
        let files = vec![
            stat("hermitix-app.exe", 7 * BYTES_PER_MB),
            stat("VCRUNTIME140.dll", 1024),
            stat("extra.pdb", 1024),
            stat("share/other/foo.txt", 1024),
            stat("sub/LICENSE", 1024),
            stat("rsvg-2-2.dll", 65 * BYTES_PER_MB),
        ];
        let out = evaluate(&cfg, "standard", &files, Some(29 * BYTES_PER_MB)).expect("ok");
        assert!(!out.passed());
        let has = |pred: fn(&Violation) -> bool| out.violations.iter().any(pred);
        assert!(
            has(|v| matches!(v, Violation::MissingBundledDll { .. })),
            "缺 bundled 应红"
        );
        assert!(
            has(|v| matches!(v, Violation::SystemDllInstalled { .. })),
            "system 混入应红"
        );
        assert!(
            has(|v| matches!(v, Violation::UnknownFile { .. })),
            "白名额外应红"
        );
        assert!(
            has(|v| matches!(v, Violation::InstallDirOverLimit { .. })),
            "安装目录超限应红"
        );
        assert!(
            has(|v| matches!(v, Violation::MsiOverLimit { .. })),
            "MSI 超限应红"
        );
        let unknown: Vec<&str> = out
            .violations
            .iter()
            .filter_map(|v| match v {
                Violation::UnknownFile { path } => Some(path.as_str()),
                _ => None,
            })
            .collect();
        for expect in [
            "extra.pdb",
            "share/other/foo.txt",
            "sub/LICENSE",
            "rsvg-2-2.dll",
        ] {
            assert!(unknown.contains(&expect), "{} 应点名", expect);
        }
    }

    /// ⑤ evaluate：未提供 MSI 不产 MSI 违例（render 给 WARN 而非 FAIL）。
    #[test]
    fn evaluate_without_msi_skips_msi_limit() {
        let cfg = parse_config(&sample_config()).expect("cfg");
        let files = vec![
            stat("hermitix-app.exe", 7 * BYTES_PER_MB),
            stat("gtk-4-1.dll", 11 * BYTES_PER_MB),
            stat("zlib1.dll", 96 * 1024),
        ];
        let out = evaluate(&cfg, "minimal", &files, None).expect("ok");
        assert!(out.passed());
        assert!(out.msi_bytes.is_none());
        assert!(out.msi_mb().is_none());
    }

    /// ⑥ evaluate：未知渠道显式失败（并列可用渠道）。
    #[test]
    fn evaluate_unknown_channel_errors() {
        let cfg = parse_config(&sample_config()).expect("cfg");
        let err = evaluate(&cfg, "beta", &[], None).expect_err("未知渠道应报错");
        assert!(err.contains("beta"), "报错应含渠道名：{}", err);
        assert!(err.contains("minimal"), "报错应列可用渠道：{}", err);
    }

    /// ⑦ scan_dir / scan_runtime_dlls：真实目录树（便当目录，禁 C 盘）。
    #[test]
    fn scan_dir_builds_file_stats() {
        let root = scratch("tree");
        std::fs::create_dir_all(root.join("share/icons/hicolor")).expect("mkdir");
        std::fs::create_dir_all(root.join("runtime")).expect("mkdir");
        std::fs::write(root.join("hermitix-app.exe"), vec![0u8; 2048]).expect("write");
        std::fs::write(root.join("gtk-4-1.dll"), vec![0u8; 4096]).expect("write");
        std::fs::write(root.join("LICENSE"), vec![0u8; 16]).expect("write");
        std::fs::write(root.join("share/icons/hicolor/x.png"), vec![0u8; 8]).expect("write");
        std::fs::write(root.join("runtime/zlib1.dll"), vec![0u8; 32]).expect("write");

        let files = scan_dir(&root).expect("scan");
        let rels: Vec<&str> = files.iter().map(|f| f.rel_path.as_str()).collect();
        assert!(
            rels.contains(&"share/icons/hicolor/x.png"),
            "子目录文件应入集"
        );
        assert!(rels.contains(&"hermitix-app.exe"));
        let exe = files
            .iter()
            .find(|f| f.rel_path == "hermitix-app.exe")
            .expect("exe");
        assert_eq!(exe.bytes, 2048);

        let dlls = scan_runtime_dlls(&root.join("runtime")).expect("scan runtime");
        assert_eq!(dlls.len(), 1);
        assert_eq!(dlls[0].rel_path, "zlib1.dll");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// ⑧ 端到端：scan + evaluate + render + JSONL 全链（FAIL 文案与趋势记录）。
    #[test]
    fn end_to_end_report_and_jsonl() {
        let cfg = parse_config(&sample_config()).expect("cfg");
        let root = scratch("end-to-end");
        std::fs::write(root.join("hermitix-app.exe"), vec![0u8; 1024]).expect("write");
        std::fs::write(root.join("stray.dll"), vec![0u8; 8]).expect("write");
        let files = scan_dir(&root).expect("scan");
        let out = evaluate(&cfg, "minimal", &files, None).expect("ok");
        assert!(!out.passed());
        let report = render(&out);
        assert!(report.contains("[FAIL]"), "报告应含 FAIL 行：{}", report);
        assert!(report.contains("结果：FAIL"), "报告末行应 FAIL");
        assert!(report.contains("stray.dll"), "报告应点名越界文件");

        let jsonl_path = root.join("size-report.jsonl");
        append_report(&jsonl_path, &out, Some("0.1.2")).expect("append");
        append_report(&jsonl_path, &out, None).expect("append");
        let text = std::fs::read_to_string(&jsonl_path).expect("read jsonl");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "JSONL 应一行一记录");
        assert!(lines[0].contains("\"version\":\"0.1.2\""));
        assert!(lines[0].contains("\"passed\":false"));
        assert!(lines[1].contains("\"version\":null"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
