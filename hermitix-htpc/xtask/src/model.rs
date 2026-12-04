//! 成员模型与门禁断言的纯函数求值。
//!
//! 铁律：断言只吃「成员模型」，绝不直接读文件；文件读取全部前移到 `workspace` 模块。
//! 因此每个规则都是 `fn(&[Member]) -> Vec<Violation>` 的纯函数，可被单测注入假象验证。

use crate::manifest::Dep;

/// 成员分类（架构裁决：Shared=core/net/cache/ui/settings；Domain=media/vision/music/book/lobby/office；App=app）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Shared,
    Domain,
    App,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Shared => "Shared",
            Kind::Domain => "Domain",
            Kind::App => "App",
        }
    }

    /// 按成员名分类（规格硬定，未知名返回 None，由发现阶段 fail-closed）。
    pub fn from_member_name(name: &str) -> Option<Kind> {
        match name {
            "hermitix-app" => Some(Kind::App),
            "hermitix-media" | "hermitix-vision" | "hermitix-music" | "hermitix-book"
            | "hermitix-lobby" | "hermitix-office" | "hermitix-learn" => Some(Kind::Domain),
            "hermitix-core" | "hermitix-net" | "hermitix-cache" | "hermitix-ui"
            | "hermitix-settings" => Some(Kind::Shared),
            _ => None,
        }
    }
}

/// R7：十二成员（12 crate，不含 app）必须全套声明的特性集。
pub const REQUIRED_FEATURES: [&str; 8] = [
    "media", "vision", "music", "book", "lobby", "office", "learn", "headless",
];

pub const CORE: &str = "hermitix-core";
pub const NET: &str = "hermitix-net";
pub const CACHE: &str = "hermitix-cache";
pub const UI: &str = "hermitix-ui";
pub const SETTINGS: &str = "hermitix-settings";
pub const APP: &str = "hermitix-app";
pub const LOBBY: &str = "hermitix-lobby";
pub const MEDIA: &str = "hermitix-media";
/// 成员名常量（不禁用：vision 域 M4 首发 sqlx 豁免 + 后续 parser 特判时启用）。
#[allow(dead_code)]
pub const VISION: &str = "hermitix-vision";
/// 成员名常量（不禁用：office 域 M7 窗口 parser 特判时启用）。
#[allow(dead_code)]
pub const OFFICE: &str = "hermitix-office";
/// 成员名常量（不禁用：learn 域 db 缓存层首发 sqlx 豁免 + 后续 parser 特判时启用）。
#[allow(dead_code)]
pub const LEARN: &str = "hermitix-learn";
/// 成员名常量（不禁用：music 域 M6 db 缓存层首发 sqlx 豁免 + 后续 parser 特判时启用）。
#[allow(dead_code)]
pub const MUSIC: &str = "hermitix-music";
/// 成员名常量（不禁用：book 域 M7 db 缓存层首发 sqlx 豁免 + 后续 parser 特判时启用）。
#[allow(dead_code)]
pub const BOOK: &str = "hermitix-book";

/// R2：域 path 依赖只准指向这五个 Shared 成员。
const DOMAIN_PATH_TARGETS: [&str; 5] = [CORE, NET, CACHE, UI, SETTINGS];

/// R3：基础设施 path 依赖只准 core；ui 额外豁免 net。
const INFRA_PATH_TARGETS: [&str; 1] = [CORE];
const UI_PATH_TARGETS: [&str; 2] = [CORE, NET];

/// R2：域 registry 依赖白名单（31 项）。
///
/// M2 扩列 7 项（02 选型表行 6 两步走裁决 + §2.3 修订行 lobby 七模块拍平面）：
/// - sqlx：仅限两步走首发域白名单成员（见 SQLX_EXEMPT_MEMBERS：lobby/media/vision/learn/music/book，藏 trait 域 Db），B3 另有「非首发成员禁 sqlx」把门；W4+ rusqlite 重写后整族删除
/// - tokio/sha2/sysinfo/walkdir/crc32fast/zip：lobby 拍平迁入依赖面（旧 hermit-* 九 crate 去重后余项）
/// - reqwest/mdns-sd/tungstenite 按 B1 禁直接依赖，一律经 hermitix-net
///
/// M2-b/#109 扩列 2 项（07 §7 spec-listed-prong 白名单三步走，仅 dev-dependencies）：
/// - mockito/tempfile：域成员契约回归 dev-dep（02 选型表行 26 测试栈 + 07 §490 mockito 纪律）；
///   两项早已在 R3 INFRA_REGISTRY_OK 32 项内（net 契约回归同款依赖，M1 已评审）
///
/// M4-c 扩列 1 项（07 §7 三步走，target='cfg(windows)' 限）：
/// - windows：vision HEIC 转码 WIC COM（VIS-15 三级回退本地半；spec=legacy VIS-15 详设
///   +旧 heic_preview.rs 实证；评审=WIC 为 Windows HEIC 解码唯一途径、无 in-registry 替代；
///   域成员须以 target 门引入，xtask B1 不受影响——net 仍是网络库唯一持有者）
///
/// M7-d 扩列 1 项（07 §7 spec-listed-prong 白名单三步走）：
/// - quick-xml：book.reader EPUB 容器解析（BOO-11 客户端自理渲染半；OCF container/
///   OPF/NCX/nav + XHTML 文本抽取）。spec=代码目录与文件布局 §4.3 reader 行
///   「EPUB/CBZ 渲染」客户端自理半 + 契约盘点 BK-3 read 直链「EPUB 客户端自理」；
///   评审=XML 流式解析无轻量替身（手写扫描对命名空间/实体/畸形文档零容错）、
///   零 unsafe 零网络、default-features=false 仅用事件读取。
const DOMAIN_REGISTRY_OK: [&str; 31] = [
    "gtk4",
    "libadwaita",
    "glib",
    "gio",
    "gdk_pixbuf",
    "serde",
    "serde_json",
    "thiserror",
    "anyhow",
    "tracing",
    "once_cell",
    "parking_lot",
    "async_channel",
    "futures",
    "uuid",
    "chrono",
    "url",
    "dirs",
    "toml",
    "clap",
    "sqlx",
    "tokio",
    "sha2",
    "sysinfo",
    "walkdir",
    "crc32fast",
    "zip",
    "mockito",
    "tempfile",
    "windows",
    "quick_xml",
];

/// R3：net/cache/ui/settings 的 registry 依赖白名单（34 项）。
///
/// M1 扩列 4 项（07 §7 spec-listed-prong 白名单三步走，逐项有实现依据）：
/// - futures-util：ws 模块流式读帧辅助（tokio-tungstenite Stream 适配）
/// - sha2：download 模块下载完整性 sha256 校验（04 §6.3）
/// - mockito：契约回归进程内 mock server（test_envelope/test_ws_sync/test_download_resume）
/// - tempfile：上述测试临时目录隔离
///
/// RT-6 扩列 1 项（07 §7 三步走，target='cfg(windows)' 限）：
/// - windows：媒体键钩子（音量键翻页 + 媒体键 TTS 段导航；spec=05 §368 翻页三
///   输入之三音量键 BOO-13 + 同节 BOO-14 媒体键映射 + 05 §493 快捷键表；
///   评审=WH_KEYBOARD_LL 会话级全局键钩为用户态收音量/媒体键唯一途径（标准键盘
///   以 VK+扫描码双通路到达 LL 钩，AHK Volume_*/Media_* 同款机制先例），无 in-registry
///   替身；仅阅读器沉浸窗可见期装钩（connect_map/unmap），非册 crate 全零（M4-c vision/
///   M7-d app 同款 target 门先例））
///
/// B-3 扩列 1 项（07 §7 三步走：spec=用户指令「登录页 mDNS 自动发现 + 下拉选择」）：
/// - mdns-sd：服务端发现区 mDNS 广播浏览（ServiceDaemon/browse/ServiceResolved）。
///   评审=net 为 Shared 层唯一 mdns 持有者（B1/B3 两条门禁只禁**域**引 mdns_sd），
///   无 in-registry 替身（xtask 自身零第三方依赖原则不含服务发现栈）。
const INFRA_REGISTRY_OK: [&str; 34] = [
    "reqwest",
    "tokio",
    "tokio_tungstenite",
    "rusqlite",
    "r2d2",
    "r2d2_sqlite",
    "notify",
    "serde",
    "serde_json",
    "thiserror",
    "anyhow",
    "tracing",
    "tracing_subscriber",
    "once_cell",
    "parking_lot",
    "async_channel",
    "futures",
    "uuid",
    "chrono",
    "url",
    "dirs",
    "toml",
    "clap",
    "gtk4",
    "libadwaita",
    "glib",
    "gio",
    "gdk_pixbuf",
    "futures-util",
    "sha2",
    "mockito",
    "tempfile",
    "windows",
    "mdns-sd",
];

/// R4：core 的 registry 依赖白名单（13 项）。
const CORE_REGISTRY_OK: [&str; 13] = [
    "serde",
    "serde_json",
    "thiserror",
    "anyhow",
    "tracing",
    "once_cell",
    "parking_lot",
    "uuid",
    "chrono",
    "url",
    "dirs",
    "toml",
    "clap",
];

/// B1：域成员禁依赖（4 项）。
const DOMAIN_FORBIDDEN: [&str; 4] = ["reqwest", "mdns_sd", "tungstenite", "libmpv"];

/// B2：core 禁依赖（3 项）。
const CORE_FORBIDDEN: [&str; 3] = ["tungstenite", "libmpv", "gstreamer"];

/// B3：全成员禁依赖（2 项）+ sqlx 例外白名单成员（M3 media 第二首发域同款两步走；
/// M4 vision 第三首发域同款；M5 learn / M6 music / M7 book 同款扩列）。
const GLOBAL_FORBIDDEN: [&str; 2] = ["async_std", "mdns"];
const SQLX: &str = "sqlx";
/// 两步走裁决（02 选型表行 6）首发域白名单：lobby（M2）/ media（M3）/ vision（M4）/
/// learn（M5）/ music（M6）/ book（M7）藏 trait 首发；W4+ rusqlite 重写后整族删除。
const SQLX_EXEMPT_MEMBERS: [&str; 6] = [LOBBY, MEDIA, VISION, LEARN, MUSIC, BOOK];

/// R6：源码禁 UI 导入的扫描对象（workspace 模块据此决定扫描谁）。
pub const UI_SCAN_MEMBERS: [&str; 3] = [CORE, NET, CACHE];

/// R5：app 入口行数上限。
const APP_MAIN_LIMIT: usize = 300;

/// 依赖名归一化：crate 名允许 `-` / `_` 两种写法，比较时统一成 `_`。
fn norm(name: &str) -> String {
    name.replace('-', "_")
}

fn in_list(list: &[&str], name: &str) -> bool {
    let key = norm(name);
    list.iter().any(|t| norm(t) == key)
}

/// 工作区成员模型（只由 workspace 模块构造）。
#[derive(Debug, Clone)]
pub struct Member {
    pub name: String,
    pub kind: Kind,
    pub manifest_path: String,
    pub deps: Vec<Dep>,
    pub features: Vec<String>,
    /// src/main.rs 或 src/lib.rs 的行数（R5 用；app 优先 main.rs）。
    pub main_rs_lines: usize,
    /// R6：src 下被禁的 UI 导入命中，格式 `相对路径:行号: 内容`。
    pub ui_import_hits: Vec<String>,
    /// R8：src/tests 下 OS 临时目录调用命中（`env::temp_dir()` / 裸
    /// `tempfile::tempdir()`），格式同 ui_import_hits；hermitix-core/src/tmp.rs
    /// （政策模块自身，doc 说明需要）为白名单不进命中。
    pub os_temp_hits: Vec<String>,
}

/// 一条违规。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub rule: &'static str,
    pub member: String,
    /// 触发对象：依赖名 / 特性名 / 源文件命中。
    pub subject: String,
    pub reason: String,
}

/// 违例对象名：dev-dependency 违例统一带 `[dev]` 前缀，便于与正式依赖区分。
fn subject_of(dep: &Dep) -> String {
    if dep.is_dev {
        format!("[dev] {}", dep.name)
    } else {
        dep.name.clone()
    }
}

fn v(rule: &'static str, member: &Member, subject: &str, reason: String) -> Violation {
    Violation {
        rule,
        member: member.name.clone(),
        subject: subject.to_string(),
        reason,
    }
}

/// 解析依赖目标成员的分类：先在成员表里找，找不到再按名字规则兜底。
fn resolve_kind(members: &[Member], name: &str) -> Option<Kind> {
    members
        .iter()
        .find(|m| m.name == name)
        .map(|m| m.kind)
        .or_else(|| Kind::from_member_name(name))
}

/// R1：域间零依赖边——任一 Domain 的 path 依赖不得指向另一 Domain。
pub fn rule_r1(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members.iter().filter(|m| m.kind == Kind::Domain) {
        for d in &m.deps {
            if !d.is_path() {
                continue;
            }
            if resolve_kind(members, &d.name) == Some(Kind::Domain) && d.name != m.name {
                out.push(v(
                    "R1",
                    m,
                    &subject_of(d),
                    format!(
                        "域成员 {} 的 path 依赖指向另一域成员（path={}）",
                        m.name,
                        d.path_target().unwrap_or("-")
                    ),
                ));
            }
        }
    }
    out
}

/// R2：域依赖白名单——path 只准 Shared 五成员；registry 只准白名单。
pub fn rule_r2(_members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in _members.iter().filter(|m| m.kind == Kind::Domain) {
        for d in &m.deps {
            if d.is_path() {
                if !in_list(&DOMAIN_PATH_TARGETS, &d.name) {
                    out.push(v(
                        "R2",
                        m,
                        &subject_of(d),
                        format!(
                            "域 path 依赖只准指向 Shared 五成员（core/net/cache/ui/settings），实际指向 {}",
                            d.name
                        ),
                    ));
                }
            } else if !in_list(&DOMAIN_REGISTRY_OK, &d.name) {
                out.push(v(
                    "R2",
                    m,
                    &d.name,
                    format!("域 registry 依赖不在白名单内：{}", d.name),
                ));
            }
        }
    }
    out
}

/// R3：net/cache/ui/settings 依赖白名单——path 只准 core（ui 豁免 net）。
pub fn rule_r3(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members
        .iter()
        .filter(|m| m.kind == Kind::Shared && m.name != CORE)
    {
        let allowed: &[&str] = if m.name == UI {
            &UI_PATH_TARGETS
        } else {
            &INFRA_PATH_TARGETS
        };
        for d in &m.deps {
            if d.is_path() {
                if !in_list(allowed, &d.name) {
                    out.push(v(
                        "R3",
                        m,
                        &subject_of(d),
                        format!(
                            "{} 的 path 依赖只准 {}，实际 {}",
                            m.name,
                            allowed.join("/"),
                            d.name
                        ),
                    ));
                }
            } else if !in_list(&INFRA_REGISTRY_OK, &d.name) {
                out.push(v(
                    "R3",
                    m,
                    &d.name,
                    format!("{} 的 registry 依赖不在白名单内：{}", m.name, d.name),
                ));
            }
        }
    }
    out
}

/// R4：core 零 path 依赖；registry 只准白名单。
pub fn rule_r4(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members.iter().filter(|m| m.name == CORE) {
        for d in &m.deps {
            if d.is_path() {
                out.push(v(
                    "R4",
                    m,
                    &subject_of(d),
                    format!("core 禁止 path 依赖（必须零工作区依赖），实际 {}", d.name),
                ));
            } else if !in_list(&CORE_REGISTRY_OK, &d.name) {
                out.push(v(
                    "R4",
                    m,
                    &subject_of(d),
                    format!("core 的 registry 依赖不在白名单内：{}", d.name),
                ));
            }
        }
    }
    out
}

/// R5：WS/app/src/main.rs ≤ 300 行。
pub fn rule_r5(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members.iter().filter(|m| m.name == APP) {
        if m.main_rs_lines > APP_MAIN_LIMIT {
            out.push(v(
                "R5",
                m,
                "src/main.rs",
                format!(
                    "app 入口行数 {} 超过上限 {}（外壳必须薄，逻辑下沉到 Service 层）",
                    m.main_rs_lines, APP_MAIN_LIMIT
                ),
            ));
        }
    }
    out
}

/// R6：core/net/cache 的 src 禁出现 `use gtk` / `use gtk4` / `use libadwaita`。
pub fn rule_r6(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members
        .iter()
        .filter(|m| UI_SCAN_MEMBERS.contains(&m.name.as_str()))
    {
        for hit in &m.ui_import_hits {
            out.push(v(
                "R6",
                m,
                hit,
                "core/net/cache 禁止出现 use gtk / use gtk4 / use libadwaita（UI 只准在 ui 域）"
                    .to_string(),
            ));
        }
    }
    out
}

/// B1：Domain 依赖禁 {reqwest, mdns_sd, tungstenite, libmpv}。
pub fn rule_b1(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members.iter().filter(|m| m.kind == Kind::Domain) {
        for d in &m.deps {
            if in_list(&DOMAIN_FORBIDDEN, &d.name) {
                out.push(v(
                    "B1",
                    m,
                    &subject_of(d),
                    format!(
                        "域成员禁止依赖 {}（网络/mDNS/播放内核由 infra 层或服务端负责）",
                        d.name
                    ),
                ));
            }
        }
    }
    out
}

/// B2：core 依赖禁 {tungstenite, libmpv, gstreamer}。
pub fn rule_b2(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members.iter().filter(|m| m.name == CORE) {
        for d in &m.deps {
            if in_list(&CORE_FORBIDDEN, &d.name) {
                out.push(v(
                    "B2",
                    m,
                    &subject_of(d),
                    format!("core 禁止依赖 {}（协议/内核不属于内核层）", d.name),
                ));
            }
        }
    }
    out
}

/// B3：全成员禁 {async-std, mdns}；sqlx 禁但例外 hermitix-lobby/hermitix-media/hermitix-vision（两步走首发域）。
pub fn rule_b3(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members {
        for d in &m.deps {
            if in_list(&GLOBAL_FORBIDDEN, &d.name) {
                out.push(v(
                    "B3",
                    m,
                    &subject_of(d),
                    format!("全成员禁止依赖 {}（运行时选型统一）", d.name),
                ));
            } else if norm(&d.name) == norm(SQLX) && !SQLX_EXEMPT_MEMBERS.contains(&m.name.as_str())
            {
                out.push(v(
                    "B3",
                    m,
                    &subject_of(d),
                    format!(
                        "sqlx 仅 {:?} 首发例外（架构裁决：藏 trait 域 Db，W4+ rusqlite 重写），{} 不得使用",
                        SQLX_EXEMPT_MEMBERS, m.name
                    ),
                ));
            }
        }
    }
    out
}

/// R7：十二成员（12 crate，不含 app）每个都必须声明特性集全套，漏一即红。
pub fn rule_r7(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members.iter().filter(|m| m.kind != Kind::App) {
        for f in REQUIRED_FEATURES {
            if !m.features.iter().any(|x| x == f) {
                out.push(v(
                    "R7",
                    m,
                    f,
                    format!("{} 未声明同名空 passthrough 特性 {}", m.name, f),
                ));
            }
        }
    }
    out
}

/// R8：全域禁写 OS 临时目录（2026-11-29 用户硬规则）——crates 下 src/tests 的 .rs
/// 不得出现 `std::env::temp_dir()` 调用或裸 `tempfile::tempdir()`（必须
/// `tempfile::tempdir_in(hermitix_core::tmp::dir())` 落 D 盘政策目录）。
/// 命中清单由 workspace 构建期扫描填充（hermitix-core/src/tmp.rs 白名单除外）。
pub fn rule_r8(members: &[Member]) -> Vec<Violation> {
    let mut out = Vec::new();
    for m in members {
        for hit in &m.os_temp_hits {
            out.push(v(
                "R8",
                m,
                hit,
                "禁止使用 OS 临时目录（%TEMP% 指向 C 盘）：改走 hermitix_core::tmp::dir()/unique() 或 tempfile::tempdir_in(政策目录)".to_string(),
            ));
        }
    }
    out
}

/// 规则函数签名。
type RuleFn = fn(&[Member]) -> Vec<Violation>;

/// 一条规则的报告（含标题，用于人读输出）。
#[derive(Debug, Clone)]
pub struct RuleReport {
    pub id: &'static str,
    pub title: &'static str,
    pub violations: Vec<Violation>,
}

impl RuleReport {
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }
}

/// 逐规则求值（纯函数，可单测）。
pub fn rule_reports(members: &[Member]) -> Vec<RuleReport> {
    let defs: [(&'static str, &'static str, RuleFn); 11] = [
        ("R1", "域间零依赖边", rule_r1),
        (
            "R2",
            "域依赖白名单（path 仅 Shared / registry 31 项）",
            rule_r2,
        ),
        (
            "R3",
            "net/cache/ui/settings 依赖白名单（path 仅 core，ui 豁免 net）",
            rule_r3,
        ),
        ("R4", "core 零 path 依赖 + registry 13 项白名单", rule_r4),
        ("R5", "app/src/main.rs ≤ 300 行", rule_r5),
        ("R6", "core/net/cache 禁 use gtk/gtk4/libadwaita", rule_r6),
        (
            "R7",
            "十二成员全套特性声明（media/vision/music/book/lobby/office/learn/headless）",
            rule_r7,
        ),
        (
            "R8",
            "全域禁 OS 临时目录（env::temp_dir()/裸 tempfile::tempdir()；须走 hermitix-core::tmp 政策目录）",
            rule_r8,
        ),
        ("B1", "域禁 reqwest/mdns_sd/tungstenite/libmpv", rule_b1),
        ("B2", "core 禁 tungstenite/libmpv/gstreamer", rule_b2),
        ("B3", "全成员禁 async-std/mdns，sqlx 仅 lobby/media/vision/learn/music/book 例外", rule_b3),
    ];
    defs.iter()
        .map(|(id, title, f)| RuleReport {
            id,
            title,
            violations: f(members),
        })
        .collect()
}

/// 平坦违规列表（测试与退出码判定用）。
pub fn evaluate(members: &[Member]) -> Vec<Violation> {
    rule_reports(members)
        .into_iter()
        .flat_map(|r| r.violations)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, deps: Vec<Dep>, features: Vec<&str>) -> Member {
        Member {
            name: name.to_string(),
            kind: Kind::from_member_name(name).unwrap_or(Kind::App),
            manifest_path: format!("ws/{}/Cargo.toml", name),
            deps,
            features: features.into_iter().map(str::to_string).collect(),
            main_rs_lines: 10,
            ui_import_hits: Vec::new(),
            os_temp_hits: Vec::new(),
        }
    }

    fn dep(name: &str) -> Dep {
        Dep {
            name: name.to_string(),
            path: None,
            optional: false,
            is_dev: false,
        }
    }

    fn path_dep(name: &str, path: &str) -> Dep {
        Dep {
            name: name.to_string(),
            path: Some(path.to_string()),
            optional: false,
            is_dev: false,
        }
    }

    fn rules_hit(out: &[Violation], rule: &str) -> bool {
        out.iter().any(|x| x.rule == rule)
    }

    /// 破坏用例①：假域间边（media 的 path 依赖指向 vision）→ R1 红。
    #[test]
    fn r1_fake_domain_to_domain_edge_is_red() {
        let members = vec![
            member(
                "hermitix-media",
                vec![path_dep("hermitix-vision", "../crates/hermitix-vision")],
                REQUIRED_FEATURES.to_vec(),
            ),
            member("hermitix-vision", vec![], REQUIRED_FEATURES.to_vec()),
        ];
        let out = evaluate(&members);
        assert!(!out.is_empty(), "应至少一条违规：{:?}", out);
        assert!(rules_hit(&out, "R1"), "应触发 R1：{:?}", out);
    }

    /// 破坏用例②：域假 reqwest（media 依赖 reqwest）→ R2 / B1 红。
    #[test]
    fn r2_b1_fake_domain_reqwest_is_red() {
        let members = vec![member(
            "hermitix-media",
            vec![dep("reqwest")],
            REQUIRED_FEATURES.to_vec(),
        )];
        let out = evaluate(&members);
        assert!(!out.is_empty(), "应至少一条违规：{:?}", out);
        assert!(rules_hit(&out, "R2"), "应触发 R2：{:?}", out);
        assert!(rules_hit(&out, "B1"), "应触发 B1：{:?}", out);
    }

    /// 破坏用例③：漏 headless 特性（某成员 features 删 headless）→ R7 红。
    #[test]
    fn r7_missing_headless_feature_is_red() {
        let members = vec![member(
            "hermitix-music",
            vec![],
            vec!["media", "vision", "music", "book", "lobby"],
        )];
        let out = evaluate(&members);
        assert!(!out.is_empty(), "应至少一条违规：{:?}", out);
        assert!(rules_hit(&out, "R7"), "应触发 R7：{:?}", out);
    }

    /// 新域注册：hermitix-office 识别为 Domain 且宣称全套 7 特性 → 全绿。
    #[test]
    fn office_member_is_domain_and_green() {
        let m = member("hermitix-office", vec![], REQUIRED_FEATURES.to_vec());
        assert_eq!(m.kind, Kind::Domain, "hermitix-office 应识别为 Domain");
        let out = evaluate(std::slice::from_ref(&m));
        assert!(out.is_empty(), "hermitix-office 应全绿：{:#?}", out);
    }

    /// 破坏用例④：hermitix-office 漏声明 office passthrough 特性 → R7 红。
    #[test]
    fn r7_office_missing_office_feature_is_red() {
        let members = vec![member(
            "hermitix-office",
            vec![],
            vec!["media", "vision", "music", "book", "lobby", "headless"],
        )];
        let out = evaluate(&members);
        assert!(!out.is_empty(), "应至少一条违规：{:?}", out);
        assert!(rules_hit(&out, "R7"), "应触发 R7：{:?}", out);
    }

    /// 当前真树全绿：解析真实工作区成员，断言零违规。
    #[test]
    fn real_workspace_tree_is_green() {
        let root = crate::workspace::workspace_root();
        let members = crate::workspace::build_model(&root).expect("真实工作区成员模型应可构建");
        assert_eq!(
            members.len(),
            13,
            "当前工作区应为 13 个成员（12 crate + app），实际 {}",
            members.len()
        );
        let out = evaluate(&members);
        assert!(out.is_empty(), "真实树应全绿，实际违规：{:#?}", out);
    }
}

#[cfg(test)]
mod extra_breaks {
    use super::*;

    fn member(name: &str, deps: Vec<Dep>, features: Vec<&str>) -> Member {
        Member {
            name: name.to_string(),
            kind: Kind::from_member_name(name).unwrap_or(Kind::App),
            manifest_path: format!("ws/{}/Cargo.toml", name),
            deps,
            features: features.into_iter().map(str::to_string).collect(),
            main_rs_lines: 10,
            ui_import_hits: Vec::new(),
            os_temp_hits: Vec::new(),
        }
    }

    fn dep(name: &str) -> Dep {
        Dep {
            name: name.to_string(),
            path: None,
            optional: false,
            is_dev: false,
        }
    }

    fn path_dep(name: &str, path: &str) -> Dep {
        Dep {
            name: name.to_string(),
            path: Some(path.to_string()),
            optional: false,
            is_dev: false,
        }
    }

    fn rules_hit(out: &[Violation], rule: &str) -> bool {
        out.iter().any(|x| x.rule == rule)
    }

    /// 追加破坏用例：net 的 path 依赖指向 ui（R3 红）、core 有 path 依赖（R4 红）、
    /// 非 lobby 成员用 sqlx（B3 红）。
    #[test]
    fn r3_r4_b3_extra_breaks_are_red() {
        let members = vec![
            member(
                "hermitix-net",
                vec![path_dep("hermitix-ui", "../crates/hermitix-ui")],
                REQUIRED_FEATURES.to_vec(),
            ),
            member(
                "hermitix-core",
                vec![path_dep("hermitix-net", "../crates/hermitix-net")],
                REQUIRED_FEATURES.to_vec(),
            ),
            member(
                "hermitix-settings",
                vec![dep("sqlx")],
                REQUIRED_FEATURES.to_vec(),
            ),
        ];
        let out = evaluate(&members);
        assert!(rules_hit(&out, "R3"), "应触发 R3：{:?}", out);
        assert!(rules_hit(&out, "R4"), "应触发 R4：{:?}", out);
        assert!(rules_hit(&out, "B3"), "应触发 B3：{:?}", out);
    }

    /// 追加破坏用例：app 入口超 300 行（R5 红）、core 源码出现 use gtk（R6 红）。
    #[test]
    fn r5_r6_extra_breaks_are_red() {
        let mut app = member("hermitix-app", vec![], vec![]);
        app.main_rs_lines = 301;
        let mut core = member("hermitix-core", vec![], REQUIRED_FEATURES.to_vec());
        core.ui_import_hits = vec!["src/lib.rs:3: use gtk4::prelude::*;".to_string()];
        let members = vec![app, core];
        let out = evaluate(&members);
        assert!(rules_hit(&out, "R5"), "应触发 R5：{:?}", out);
        assert!(rules_hit(&out, "R6"), "应触发 R6：{:?}", out);
    }

    /// R8 破坏用例：成员源码命中 OS 临时目录调用（红）；零命中不触发。
    #[test]
    fn r8_os_temp_hits_are_red_and_clean_is_green() {
        let mut media = member("hermitix-media", vec![], REQUIRED_FEATURES.to_vec());
        media.os_temp_hits = vec![
            "src/downloads.rs:236: let dir = std::env::temp_dir()...".to_string(),
            "tests/x.rs:9: let dir = tempfile::tempdir()...".to_string(),
        ];
        let out = evaluate(&[media.clone()]);
        assert!(rules_hit(&out, "R8"), "应触发 R8：{:?}", out);
        assert_eq!(
            out.iter().filter(|x| x.rule == "R8").count(),
            2,
            "命中几条报几条"
        );
        // 干净成员不触发
        media.os_temp_hits = Vec::new();
        let clean = evaluate(&[media]);
        assert!(!rules_hit(&clean, "R8"), "零命中不得误报：{:?}", clean);
    }

    /// sqlx 白名单反向验证：hermitix-lobby 用 sqlx 不触发 B3。
    #[test]
    fn lobby_sqlx_is_exempt() {
        let members = vec![member(
            "hermitix-lobby",
            vec![dep("sqlx")],
            REQUIRED_FEATURES.to_vec(),
        )];
        let out = evaluate(&members);
        assert!(!rules_hit(&out, "B3"), "lobby 的 sqlx 应被豁免：{:?}", out);
    }

    /// M3 media 第二首发域豁免验证：hermitix-media 用 sqlx 不触发 B3。
    #[test]
    fn media_sqlx_is_exempt() {
        let members = vec![member(
            "hermitix-media",
            vec![dep("sqlx")],
            REQUIRED_FEATURES.to_vec(),
        )];
        let out = evaluate(&members);
        assert!(!rules_hit(&out, "B3"), "media 的 sqlx 应被豁免：{:?}", out);
    }

    /// 域 path 依赖指向 Shared 成员（合法）不触发 R1/R2。
    #[test]
    fn domain_path_dep_on_shared_is_clean() {
        let members = vec![member(
            "hermitix-media",
            vec![path_dep("hermitix-core", "../crates/hermitix-core")],
            REQUIRED_FEATURES.to_vec(),
        )];
        let out = evaluate(&members);
        assert!(out.is_empty(), "合法 path 依赖应全绿：{:?}", out);
    }
}

#[cfg(test)]
mod dev_dep_breaks {
    use super::*;

    fn member_from_manifest(text: &str, name: &str) -> Member {
        let view = crate::manifest::parse_manifest(text);
        Member {
            name: name.to_string(),
            kind: Kind::from_member_name(name).unwrap_or(Kind::App),
            manifest_path: format!("ws/{}/Cargo.toml", name),
            deps: view.deps.clone(),
            features: REQUIRED_FEATURES.iter().map(|s| s.to_string()).collect(),
            main_rs_lines: 10,
            ui_import_hits: Vec::new(),
            os_temp_hits: Vec::new(),
        }
    }

    /// 破坏用例：合成域成员 manifest，dev-dependencies 含 tungstenite → 报违且带 `[dev]` 前缀。
    ///
    /// 这是 dev-deps 纳入断言的核心回归：若不纳入，「域成员加 dev-dep tungstenite」即可绕过 B1。
    #[test]
    fn dev_dependency_of_forbidden_crate_is_flagged_with_dev_prefix() {
        let text = "[package]\nname = \"hermitix-media\"\nversion.workspace = true\n\n[dependencies]\n\n[dev-dependencies]\ntungstenite = \"0.24\"\n";
        let view = crate::manifest::parse_manifest(text);
        assert_eq!(view.deps.len(), 1, "{:?}", view.deps);
        assert!(view.deps[0].is_dev, "应识别为 dev-dependency");

        let member = member_from_manifest(text, "hermitix-media");
        let out = evaluate(&[member]);
        assert!(!out.is_empty(), "dev-dep tungstenite 应有违例");
        assert!(out.iter().any(|v| v.rule == "B1"), "应触发 B1：{:?}", out);
        assert!(
            out.iter()
                .any(|v| v.rule == "B1" && v.subject.starts_with("[dev]")),
            "dev-dep 违例应带 [dev] 前缀：{:?}",
            out
        );
    }

    /// 单测：域白名单内的 dev-dep（serde_json）不报违。
    ///
    /// 注意：域 dev-dep 引白名单外 crate（如 L3 集成测试要用的 mockito / tempfile / wiremock）
    /// 会触发 R2，届时按 07 §7 spec-listed-prong 白名单三步走，不得直接放宽默认白名单。
    #[test]
    fn whitelisted_dev_dependency_is_clean() {
        let text = "[package]\nname = \"hermitix-media\"\nversion.workspace = true\n\n[dependencies]\n\n[dev-dependencies]\nserde_json = \"1\"\n";
        let member = member_from_manifest(text, "hermitix-media");
        let out = evaluate(&[member]);
        assert!(out.is_empty(), "白名单内 dev-dep 应全绿：{:?}", out);
    }
}
