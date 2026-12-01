//! epub（M7-d）：EPUB 容器解析（BOO-11 多格式渲染的「客户端自理」半）。
//!
//! 契约锚点：书籍契约盘点 §3 BK-3「GET /api/books/{id}/read 回 presign JSON……
//! PDF 直开 / **EPUB 客户端自理**」；渲染守卫见 `reader::ensure_renderable`
//! （DDL format CHECK 闭集 pdf/epub；cbz 拒渲染并提示，登记待裁）。
//!
//! 施工展开口径：
//! - **纯内存解析**：字节入（经 `net::download` 全域唯一下载或本地离线文件）、
//!   `EpubDoc` 出——本模块零网络、零文件 IO、零 GTK；EPUB = ZIP（OCF 容器）+
//!   XML（container/OPF/NCX/nav/XHTML），依赖 zip 2.2 + quick-xml 0.41（R2 域
//!   registry 白名单内，07 §7 三步走已评审）。
//! - **链路**：`META-INF/container.xml` → OPF full-path → metadata（dc:title/
//!   dc:creator）+ manifest + spine 阅读序 → nav（EPUB3 `properties="nav"` 的
//!   nav.xhtml 或 EPUB2 `application/x-dtbncx+xml` NCX）→ 各内容文档 XHTML
//!   文本抽取（块级元素断段、`<head>` 剔除、实体解码）。
//! - **事件不借 reader**：一律 `Reader::from_str`（事件生命周期绑输入串而非
//!   reader 借用），故 Start 臂内可再调读接口取内嵌文本。
//! - **命名空间**：按原始限定名匹配（`dc:title`/`epub:type` 等 EPUB 惯例前缀），
//!   不做通用命名空间解析；畸形文档走 Validation 上抛，不静默出空书。
//! - **失败收敛**：非 ZIP / 缺 container.xml / 空 spine / XML 畸形 / 内容全失
//!   → `BookError::Validation`（带原因文案）。
//! - 章节标题优先取 nav 标签；无 nav 条目回「第 N 节」（1 起）。章节序号从 0。

use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::Reader;
use zip::ZipArchive;

use crate::client::BookError;

/// EPUB 解析产物（章节序号 = 目录跳转、分页、进度标记的事实源）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EpubDoc {
    /// OPF `dc:title`（缺失空串）。
    pub title: String,
    /// OPF `dc:creator` 首个（缺失空串）。
    pub author: String,
    /// spine 阅读序章节（含正文文本）。
    pub chapters: Vec<EpubChapter>,
    /// 目录（nav 标签 + 目标章节序号；无 nav 时空表）。
    pub toc: Vec<TocEntry>,
}

/// 单章（标题 + 正文；正文段间以 `\n\n` 连接）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpubChapter {
    pub title: String,
    pub text: String,
}

/// 目录条目（label 展示，chapter 为 `EpubDoc::chapters` 下标）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TocEntry {
    pub label: String,
    pub chapter: usize,
}

/// 块级元素集合（起始/结束均断段；`<br>` 亦断段）。
const BLOCK_TAGS: [&str; 12] = [
    "p",
    "div",
    "li",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "section",
    "article",
];

/// XML 预定义实体解析（`GeneralRef` 事件按名解析；未知引用剔除——内容抽取
/// 场景保正文不残留裸 `&`）。
fn resolve_general_ref(name: &str) -> Option<String> {
    match name {
        "amp" => Some(String::from("&")),
        "lt" => Some(String::from("<")),
        "gt" => Some(String::from(">")),
        "quot" => Some(String::from("\"")),
        "apos" => Some(String::from("'")),
        _ if name.starts_with("#x") || name.starts_with("#X") => {
            u32::from_str_radix(&name[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .map(String::from)
        }
        _ if name.starts_with('#') => name[1..]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(String::from),
        _ => None,
    }
}

/// 读 ZIP 条目为字符串（UTF-8 lossy；条目不存在返 None；大小写不敏感重试一次）。
fn read_zip_text<R: Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
) -> Option<String> {
    for candidate in [path.to_string(), path.to_lowercase()] {
        if let Ok(mut entry) = archive.by_name(&candidate) {
            let mut buf = Vec::new();
            if entry.read_to_end(&mut buf).is_ok() {
                return Some(String::from_utf8_lossy(&buf).into_owned());
            }
        }
    }
    None
}

/// 取条目标号名（quick-xml `BytesStart::name` 原始限定名，如 `dc:title`）。
fn tag_name(start: &quick_xml::events::BytesStart) -> String {
    String::from_utf8_lossy(start.name().as_ref()).into_owned()
}

/// 取属性值（实体解码 + XML 属性空白归一 `\t\r\n`→空格；缺省 None）。
fn attr_value(start: &quick_xml::events::BytesStart, want: &str) -> Option<String> {
    for attr in start.attributes().flatten() {
        if attr.key.as_ref() == want.as_bytes() {
            return attr
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(|v| v.into_owned());
        }
    }
    None
}

/// `properties` 属性是否含指定 token（nav 宽松判定）。
fn properties_has(start: &quick_xml::events::BytesStart, token: &str) -> bool {
    attr_value(start, "properties")
        .map(|v| v.split_whitespace().any(|p| p == token))
        .unwrap_or(false)
}

/// OCF：container.xml → OPF full-path（缺失返 None）。
fn container_opf_path(xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) if tag_name(e) == "rootfile" => {
                return attr_value(e, "full-path").filter(|p| !p.trim().is_empty());
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// 结构化的 OPF 视图（spine 已按 manifest 解析前保持 idref 序）。
struct Opf {
    title: String,
    author: String,
    /// id → (href, media-type)。
    items: HashMap<String, (String, String)>,
    /// spine itemref 全序（EPUB3 已弃用 linear；non-linear 过滤待裁）。
    spine: Vec<String>,
    nav_href: Option<String>,
    ncx_href: Option<String>,
}

/// 收集 manifest item（Start/Empty 两形态共用；nav/ncx 线索同源）。
fn collect_manifest_item(
    e: &quick_xml::events::BytesStart,
    items: &mut HashMap<String, (String, String)>,
    nav_href: &mut Option<String>,
    ncx_href: &mut Option<String>,
) {
    if let (Some(id), Some(href)) = (attr_value(e, "id"), attr_value(e, "href")) {
        let media = attr_value(e, "media-type").unwrap_or_default();
        if properties_has(e, "nav") {
            *nav_href = Some(href.clone());
        }
        if media == "application/x-dtbncx+xml" {
            *ncx_href = Some(href.clone());
        }
        items.insert(id, (href, media));
    }
}

/// 解析 OPF：metadata + manifest + spine + nav/ncx 线索。
fn parse_opf(xml: &str) -> Result<Opf, BookError> {
    let mut title = String::new();
    let mut author = String::new();
    let mut items: HashMap<String, (String, String)> = HashMap::new();
    let mut spine: Vec<String> = Vec::new();
    let mut nav_href: Option<String> = None;
    let mut ncx_href: Option<String> = None;
    let mut in_metadata = false;
    let mut in_manifest = false;
    let mut in_spine = false;
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let tag = tag_name(e);
                match tag.as_str() {
                    "metadata" => in_metadata = true,
                    "manifest" => in_manifest = true,
                    "spine" => in_spine = true,
                    _ => {}
                }
                if in_metadata && tag == "dc:title" && title.is_empty() {
                    title = read_inner_text(&mut reader)?;
                } else if in_metadata && tag == "dc:creator" && author.is_empty() {
                    author = read_inner_text(&mut reader)?;
                }
                if in_manifest && tag == "item" {
                    collect_manifest_item(e, &mut items, &mut nav_href, &mut ncx_href);
                }
                if in_spine && tag == "itemref" {
                    if let Some(idref) = attr_value(e, "idref") {
                        spine.push(idref);
                    }
                }
            }
            // 自闭合形态（`<item .../>`、`<itemref .../>` 为 EPUB 惯例写法）：
            // quick-xml 产出 Empty 而非 Start+End，须同态收集（只收属性，
            // 无内嵌文本可读）。
            Ok(Event::Empty(ref e)) => {
                let tag = tag_name(e);
                if in_manifest && tag == "item" {
                    collect_manifest_item(e, &mut items, &mut nav_href, &mut ncx_href);
                }
                if in_spine && tag == "itemref" {
                    if let Some(idref) = attr_value(e, "idref") {
                        spine.push(idref);
                    }
                }
            }
            Ok(Event::End(ref e)) => match String::from_utf8_lossy(e.name().as_ref()).as_ref() {
                "metadata" => in_metadata = false,
                "manifest" => in_manifest = false,
                "spine" => in_spine = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(BookError::Validation(format!("EPUB OPF 解析失败：{e}"))),
            _ => {}
        }
    }
    Ok(Opf {
        title,
        author,
        items,
        spine,
        nav_href,
        ncx_href,
    })
}

/// 读当前元素的直接文本（自 Start 事件已消费起，至配对 End；含 GeneralRef
/// 解码；遇子元素递归收敛其文本）。
fn read_inner_text(reader: &mut Reader<&[u8]>) -> Result<String, BookError> {
    let mut out = String::new();
    let mut depth = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Start(_)) => depth += 1,
            Ok(Event::Text(ref t)) => {
                let text = t
                    .decode()
                    .map_err(|e| BookError::Validation(format!("EPUB 文本解码失败：{e}")))?;
                out.push_str(&text);
            }
            Ok(Event::GeneralRef(ref r)) => {
                let name = String::from_utf8_lossy(r.as_ref()).into_owned();
                if let Some(resolved) = resolve_general_ref(&name) {
                    out.push_str(&resolved);
                }
            }
            Ok(Event::CData(ref c)) => out.push_str(&String::from_utf8_lossy(c.as_ref())),
            Ok(Event::End(_)) => {
                if depth == 0 {
                    return Ok(out.trim().to_string());
                }
                depth -= 1;
            }
            Ok(Event::Eof) => return Ok(out.trim().to_string()),
            Err(e) => return Err(BookError::Validation(format!("EPUB 元数据解析失败：{e}"))),
            _ => {}
        }
    }
}

/// XHTML 内容文档 → 正文文本（块级断段、跳过 `<head>`）。
pub fn extract_xhtml_text(xml: &str) -> Result<String, BookError> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_head = false;
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let tag = tag_name(e);
                if tag == "head" {
                    in_head = true;
                } else if !in_head
                    && (BLOCK_TAGS.contains(&tag.as_str()) || tag == "br")
                    && !current.trim().is_empty()
                {
                    paragraphs.push(current.trim().to_string());
                    current.clear();
                }
            }
            Ok(Event::Empty(ref e)) => {
                let tag = tag_name(e);
                if !in_head
                    && (BLOCK_TAGS.contains(&tag.as_str()) || tag == "br")
                    && !current.trim().is_empty()
                {
                    paragraphs.push(current.trim().to_string());
                    current.clear();
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                if tag == "head" {
                    in_head = false;
                } else if !in_head
                    && BLOCK_TAGS.contains(&tag.as_str())
                    && !current.trim().is_empty()
                {
                    paragraphs.push(current.trim().to_string());
                    current.clear();
                }
            }
            Ok(Event::Text(ref t)) => {
                if !in_head {
                    let text = t
                        .decode()
                        .map_err(|e| BookError::Validation(format!("EPUB 正文解码失败：{e}")))?;
                    current.push_str(&text);
                }
            }
            Ok(Event::GeneralRef(ref r)) => {
                if !in_head {
                    let name = String::from_utf8_lossy(r.as_ref()).into_owned();
                    if let Some(resolved) = resolve_general_ref(&name) {
                        current.push_str(&resolved);
                    }
                }
            }
            Ok(Event::CData(ref c)) => {
                if !in_head {
                    current.push_str(&String::from_utf8_lossy(c.as_ref()));
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(BookError::Validation(format!("EPUB 正文解析失败：{e}"))),
            _ => {}
        }
    }
    if !current.trim().is_empty() {
        paragraphs.push(current.trim().to_string());
    }
    Ok(paragraphs.join("\n\n"))
}

/// href 归一（去 fragment/query、相对 OPF 目录拼接、`.`/`..` 归一）。
fn normalize_href(href: &str, opf_dir: &str) -> String {
    let without_fragment = href.split('#').next().unwrap_or(href);
    let mut path = String::new();
    if without_fragment.starts_with('/') {
        path.push_str(without_fragment.trim_start_matches('/'));
    } else if !opf_dir.is_empty() {
        path.push_str(opf_dir);
        if !opf_dir.ends_with('/') {
            path.push('/');
        }
        path.push_str(without_fragment);
    } else {
        path.push_str(without_fragment);
    }
    let mut segments: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    segments.join("/")
}

/// EPUB3 nav.xhtml → 目录条目（`<nav epub:type="toc">` 内 `<a>`；href 目标无
/// 对应 spine 章节时丢弃该条目——指向非阅读序内容的锚不产生跳转）。
fn parse_nav_document(
    xml: &str,
    opf_dir: &str,
    href_to_chapter: &HashMap<String, usize>,
) -> Result<Vec<TocEntry>, BookError> {
    let mut entries = Vec::new();
    let mut in_toc = false;
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let tag = tag_name(e);
                if tag == "nav" {
                    in_toc = attr_value(e, "epub:type")
                        .map(|v| v.split_whitespace().any(|t| t == "toc"))
                        .unwrap_or(false);
                } else if in_toc && tag == "a" {
                    let aria_label = attr_value(e, "aria-label").unwrap_or_default();
                    if let Some(href) = attr_value(e, "href") {
                        let key = normalize_href(&href, opf_dir);
                        if let Some(&chapter) = href_to_chapter.get(&key) {
                            let text = read_inner_text(&mut reader)?;
                            let label = if !text.is_empty() { text } else { aria_label };
                            if !label.is_empty() {
                                entries.push(TocEntry { label, chapter });
                            }
                            continue;
                        }
                    }
                }
            }
            // 自闭合 `<a href="..."/>`（无内嵌文本）：标签回落 aria-label。
            Ok(Event::Empty(ref e)) => {
                if in_toc && tag_name(e) == "a" {
                    if let Some(href) = attr_value(e, "href") {
                        let key = normalize_href(&href, opf_dir);
                        if let Some(&chapter) = href_to_chapter.get(&key) {
                            let label = attr_value(e, "aria-label").unwrap_or_default();
                            if !label.is_empty() {
                                entries.push(TocEntry { label, chapter });
                            }
                        }
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                if String::from_utf8_lossy(e.name().as_ref()) == "nav" {
                    in_toc = false;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(BookError::Validation(format!("EPUB nav 解析失败：{e}"))),
            _ => {}
        }
    }
    Ok(entries)
}

/// EPUB2 NCX → 目录条目（`<navPoint>` 的 `navLabel/text` + `content src`）。
fn parse_ncx_document(
    xml: &str,
    opf_dir: &str,
    href_to_chapter: &HashMap<String, usize>,
) -> Result<Vec<TocEntry>, BookError> {
    let mut entries = Vec::new();
    let mut in_nav_point = false;
    let mut in_nav_label = false;
    let mut in_text = false;
    let mut label = String::new();
    let mut href: Option<String> = None;
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let tag = tag_name(e);
                match tag.as_str() {
                    "navPoint" => {
                        in_nav_point = true;
                        label.clear();
                        href = None;
                    }
                    "navLabel" if in_nav_point => in_nav_label = true,
                    "text" if in_nav_label => in_text = true,
                    "content" if in_nav_point => href = attr_value(e, "src"),
                    _ => {}
                }
            }
            // `<content src="..."/>` 自闭合为 EPUB2 NCX 惯例写法（Empty 事件）。
            Ok(Event::Empty(ref e)) => {
                if in_nav_point && tag_name(e) == "content" {
                    href = attr_value(e, "src");
                }
            }
            Ok(Event::Text(ref t)) => {
                if in_text {
                    if let Ok(text) = t.decode() {
                        label.push_str(&text);
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                match tag.as_str() {
                    "text" if in_text => in_text = false,
                    "navLabel" if in_nav_label => in_nav_label = false,
                    "navPoint" => {
                        in_nav_point = false;
                        if let (Some(href), true) = (href.take(), !label.trim().is_empty()) {
                            let key = normalize_href(&href, opf_dir);
                            if let Some(&chapter) = href_to_chapter.get(&key) {
                                entries.push(TocEntry {
                                    label: label.trim().to_string(),
                                    chapter,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(BookError::Validation(format!("EPUB NCX 解析失败：{e}"))),
            _ => {}
        }
    }
    Ok(entries)
}

/// 解析 EPUB 字节 → `EpubDoc`（纯内存；零网络零文件 IO）。
pub fn parse_epub(bytes: &[u8]) -> Result<EpubDoc, BookError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes.to_vec()))
        .map_err(|e| BookError::Validation(format!("EPUB 容器解析失败（非 ZIP）：{e}")))?;

    let container = read_zip_text(&mut archive, "META-INF/container.xml").ok_or_else(|| {
        BookError::Validation(String::from(
            "EPUB 缺少 META-INF/container.xml（非 OCF 合规容器）",
        ))
    })?;
    let opf_path = container_opf_path(&container)
        .ok_or_else(|| BookError::Validation(String::from("EPUB container.xml 未声明 rootfile")))?;
    let opf_xml = read_zip_text(&mut archive, &opf_path)
        .ok_or_else(|| BookError::Validation(format!("EPUB OPF 条目缺失：{opf_path}")))?;
    let opf_dir = opf_path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");

    let opf = parse_opf(&opf_xml)?;
    if opf.spine.is_empty() {
        return Err(BookError::Validation(String::from(
            "EPUB OPF spine 为空（无阅读序）",
        )));
    }

    // spine → (归一 href, 章节序号)；内容文档逐章抽取。
    let mut href_to_chapter: HashMap<String, usize> = HashMap::new();
    let mut chapters: Vec<EpubChapter> = Vec::new();
    for idref in &opf.spine {
        let Some((raw_href, media)) = opf.items.get(idref) else {
            continue; // manifest 无对应 item 的 idref：跳过（病文档容错）
        };
        if !media.is_empty()
            && media != "application/xhtml+xml"
            && media != "text/html"
            && media != "application/x-dtbook+xml"
        {
            continue; // 非内容文档（图片/字体/CSS/音频）：不进阅读序
        }
        let key = normalize_href(raw_href, opf_dir);
        let Some(xml) = read_zip_text(&mut archive, &key) else {
            continue; // 条目缺失的 spine 项：跳过
        };
        let text = extract_xhtml_text(&xml)?;
        if text.trim().is_empty() {
            continue; // 纯封面/空白文档：不占章节号
        }
        href_to_chapter.insert(key, chapters.len());
        chapters.push(EpubChapter {
            title: String::new(),
            text,
        });
    }
    if chapters.is_empty() {
        return Err(BookError::Validation(String::from(
            "EPUB 无可抽取正文（spine 内容全部缺失或空白）",
        )));
    }

    // 目录（EPUB3 nav 优先，EPUB2 NCX 兜底）；章节标题回填。
    let mut toc = Vec::new();
    if let Some(nav) = opf
        .nav_href
        .as_ref()
        .and_then(|nav| read_zip_text(&mut archive, &normalize_href(nav, opf_dir)))
    {
        toc = parse_nav_document(&nav, opf_dir, &href_to_chapter)?;
    }
    if toc.is_empty() {
        if let Some(ncx) = opf
            .ncx_href
            .as_ref()
            .and_then(|ncx| read_zip_text(&mut archive, &normalize_href(ncx, opf_dir)))
        {
            toc = parse_ncx_document(&ncx, opf_dir, &href_to_chapter)?;
        }
    }
    for (index, chapter) in chapters.iter_mut().enumerate() {
        chapter.title = toc
            .iter()
            .find(|entry| entry.chapter == index)
            .map(|entry| entry.label.clone())
            .unwrap_or_else(|| format!("第 {} 节", index + 1));
    }

    Ok(EpubDoc {
        title: opf.title,
        author: opf.author,
        chapters,
        toc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// 内存 EPUB 夹具（OCF + EPUB3 nav + fragment 锚 + 实体 + CSS 干扰项）。
    fn build_epub() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<()> = zip::write::FileOptions::default();
        let put = |zip: &mut zip::ZipWriter<Cursor<Vec<u8>>>, name: &str, body: &str| {
            zip.start_file(name, opts).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        };
        put(&mut zip, "mimetype", "application/epub+zip");
        put(
            &mut zip,
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        );
        put(
            &mut zip,
            "OEBPS/content.opf",
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>测试之书</dc:title><dc:creator>测试作者</dc:creator></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/><item id="c2" href="text/c2.xhtml" media-type="application/xhtml+xml"/><item id="css" href="style.css" media-type="text/css"/></manifest><spine><itemref idref="c1"/><itemref idref="c2"/></spine></package>"#,
        );
        put(
            &mut zip,
            "OEBPS/nav.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><title>目录</title></head><body><nav epub:type="toc"><h1>目 录</h1><ol><li><a href="text/c1.xhtml">第一章 起点</a></li><li><a href="text/c2.xhtml#sec">第二章 途中 &amp; 终点</a></li></ol></nav></body></html>"#,
        );
        put(
            &mut zip,
            "OEBPS/text/c1.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>第一章</title><style>p{}</style></head><body><h1>第一章 起点</h1><p>这是第一章第一段。</p><p>这是第一章第二段，含实体 &amp; 与 '引号'。</p><br/><p>回车后第三段。</p></body></html>"#,
        );
        put(
            &mut zip,
            "OEBPS/text/c2.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>第二章</title></head><body><section><p>第二章唯一段落，很长很长……</p><p>它跨越一个超长锚点用于定位测试。</p></section></body></html>"#,
        );
        put(&mut zip, "OEBPS/style.css", "p { margin: 0; }");
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn parse_epub_extracts_metadata_spine_and_toc() {
        let doc = parse_epub(&build_epub()).expect("解析应成功");
        assert_eq!(doc.title, "测试之书");
        assert_eq!(doc.author, "测试作者");
        assert_eq!(doc.chapters.len(), 2, "CSS 不进阅读序");
        assert_eq!(doc.chapters[0].title, "第一章 起点", "标题取 nav 标签");
        assert_eq!(doc.chapters[1].title, "第二章 途中 & 终点", "nav 实体解码");
        assert_eq!(doc.toc.len(), 2);
        assert_eq!(doc.toc[0].chapter, 0);
        assert_eq!(doc.toc[1].chapter, 1, "fragment 锚点循 spine");
        let text = &doc.chapters[0].text;
        assert!(!text.contains("<style>"), "head 内容应剔除");
        assert_eq!(
            text,
            "第一章 起点\n\n这是第一章第一段。\n\n这是第一章第二段，含实体 & 与 '引号'。\n\n回车后第三段。",
            "块级断段与实体解码"
        );
    }

    /// 无 nav/NCX 的 EPUB 夹具（manifest 不含 nav 属性项 → 目录空 → 标题回落序号）。
    fn build_epub_without_nav() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<()> = zip::write::FileOptions::default();
        let put = |zip: &mut zip::ZipWriter<Cursor<Vec<u8>>>, name: &str, body: &str| {
            zip.start_file(name, opts).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        };
        put(&mut zip, "mimetype", "application/epub+zip");
        put(
            &mut zip,
            "META-INF/container.xml",
            r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
        );
        put(
            &mut zip,
            "OEBPS/content.opf",
            r#"<?xml version="1.0" encoding="utf-8"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>无目录之书</dc:title></metadata><manifest><item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/><item id="c2" href="text/c2.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="c1"/><itemref idref="c2"/></spine></package>"#,
        );
        put(
            &mut zip,
            "OEBPS/text/c1.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p>第一节正文。</p></body></html>"#,
        );
        put(
            &mut zip,
            "OEBPS/text/c2.xhtml",
            r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p>第二节正文。</p></body></html>"#,
        );
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn chapter_title_falls_back_to_ordinal_without_nav() {
        let doc = parse_epub(&build_epub_without_nav()).expect("解析应成功");
        assert!(doc.toc.is_empty(), "无 nav/NCX → 目录空");
        assert_eq!(doc.chapters.len(), 2);
        assert_eq!(doc.chapters[0].title, "第 1 节", "无目录回落序号（1 起）");
        assert_eq!(doc.chapters[1].title, "第 2 节");
    }

    #[test]
    fn non_zip_bytes_rejected() {
        let err = parse_epub(b"%PDF-1.7 not a zip").expect_err("非 ZIP 应拒");
        assert!(matches!(err, BookError::Validation(_)), "实际: {err:?}");
    }

    #[test]
    fn missing_container_rejected() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<()> = zip::write::FileOptions::default();
        zip.start_file("readme.txt", opts).unwrap();
        zip.write_all(b"hello").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let err = parse_epub(&bytes).expect_err("缺 container 应拒");
        assert!(matches!(err, BookError::Validation(_)), "实际: {err:?}");
    }

    #[test]
    fn empty_spine_rejected() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<()> = zip::write::FileOptions::default();
        zip.start_file("META-INF/container.xml", opts).unwrap();
        zip.write_all(
            br#"<container><rootfiles><rootfile full-path="a.opf"/></rootfiles></container>"#,
        )
        .unwrap();
        zip.start_file("a.opf", opts).unwrap();
        zip.write_all(br#"<package><metadata/><manifest/><spine></spine></package>"#)
            .unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let err = parse_epub(&bytes).expect_err("空 spine 应拒");
        assert!(matches!(err, BookError::Validation(_)), "实际: {err:?}");
    }

    #[test]
    fn href_normalization_resolves_relative_and_fragments() {
        assert_eq!(
            normalize_href("text/c1.xhtml#sec", "OEBPS"),
            "OEBPS/text/c1.xhtml"
        );
        assert_eq!(
            normalize_href("../c2.xhtml", "OEBPS/text"),
            "OEBPS/c2.xhtml"
        );
        assert_eq!(normalize_href("/c3.xhtml", "OEBPS"), "c3.xhtml");
        assert_eq!(normalize_href("c1.xhtml", ""), "c1.xhtml");
    }

    #[test]
    fn general_ref_decodes_predefined_and_numeric() {
        assert_eq!(resolve_general_ref("amp").as_deref(), Some("&"));
        assert_eq!(resolve_general_ref("#x4F60").as_deref(), Some("你"));
        assert_eq!(resolve_general_ref("#20320").as_deref(), Some("你"));
        assert_eq!(resolve_general_ref("nbsp"), None, "未知引用剔除");
    }

    #[test]
    fn extract_xhtml_skips_head_and_splits_blocks() {
        let xml = r#"<html><head><title>t</title><meta/></head><body><div>一段</div><div>二段</div><ul><li>甲</li><li>乙</li></ul></body></html>"#;
        let text = extract_xhtml_text(xml).unwrap();
        assert_eq!(text, "一段\n\n二段\n\n甲\n\n乙");
    }

    #[test]
    fn extract_xhtml_empty_text_is_empty() {
        assert_eq!(
            extract_xhtml_text("<html><body><p></p></body></html>").unwrap(),
            ""
        );
    }
}
