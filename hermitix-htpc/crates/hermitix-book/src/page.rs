//! page（M7-d）：阅读分页派生（BOO-12 排版 + BOO-13 翻页的页模型）。
//!
//! 契约锚点：05 §368「阅读器：沉浸全屏 + 工具栏自动隐藏；Aa 排版面板四旋钮
//! （字号 12~32px clamp、行距 1.2~2.0、边距 0~0.25、主题 light/dark/sepia）×
//! 全局 font_scale 叠加；翻页三方式……书签/目录抽屉/进度条」；05 §143
//! `clamp(book.font_size × font_scale, 12, 32)`（行距/边距不乘全局）。
//!
//! 施工展开口径：
//! - **字符预算分页（v1）**：真实排版需 Pango 文本测量（GTK TextView 布局），
//!   归 ui 层渲染面；本模块提供**确定性、可单测**的字符预算页模型：页字符数
//!   由（视口 × 排版 knob × effective 字号）纯函数推导，段落优先整段入页、
//!   超预算单段按字符硬切（不切断 UTF-8 序列）。v1 估算口径登记待裁（真实
//!   排版测量接入后本模型降级为页数预估器，API 不变）。
//! - **位置不丢（FM-BOO-12）**：排版切换 ≤1s 重排后，调用方以当前页前
//!   ANCHOR_CHARS 个字符为锚经 `locate_page` 找回页号，不按旧页号直跳。
//! - **章节序从 0**；`BookLayout::chapter_starts` 末位哨兵 = 总页数
//!   （`page_count()` 同 `turn_page` 钳制共用同一事实源）。

use crate::epub::EpubDoc;
use crate::reader::Typography;

/// 锚点长度（重排后按页首前缀定位）。
pub const ANCHOR_CHARS: usize = 12;

/// 阅读视口（px；ui 层按内容区实际尺寸回传）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub width_px: f32,
    pub height_px: f32,
}

/// 单页视图（chapter=章节序号；text=本页正文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageView {
    pub chapter: usize,
    pub text: String,
}

/// 整书页模型（pages 扁平化；chapter_starts[i]=第 i 章首页，哨兵=总页数）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BookLayout {
    pub pages: Vec<PageView>,
    pub chapter_starts: Vec<usize>,
}

/// 每页字符预算（05 §2.3 clamp 公式的预算半：effective 字号由调用方按全局
/// font_scale 叠加后传入；边距 knob 同时压缩宽高两向）。
///
/// v1 估算常量（§待裁 P-BOO-12）：`CHAR_ADVANCE_EM=0.85`=中英混排平均字符
/// 推进系数（CJK≈1em、拉丁≈0.5em 的阅读类书籍经验混合值），仅用于预算推导，
/// 不影响渲染保真。
pub fn chars_per_page(t: &Typography, effective_font_px: f32, viewport: &Viewport) -> usize {
    const CHAR_ADVANCE_EM: f32 = 0.85;
    let usable_w = viewport.width_px * (1.0 - 2.0 * t.margin).max(0.05);
    let usable_h = viewport.height_px * (1.0 - 2.0 * t.margin).max(0.05);
    let chars_per_line = (usable_w / (effective_font_px * CHAR_ADVANCE_EM)).floor() as i64;
    let lines_per_page = (usable_h / (effective_font_px * t.line_height)).floor() as i64;
    let budget = chars_per_line.max(1) * lines_per_page.max(1);
    budget.clamp(1, 20_000) as usize
}

/// 章节正文 → 页文本切分（段落优先整段入页；超预算单段字符硬切不截断 UTF-8）。
/// 段间分隔符 `\n\n` 计入页字符预算（渲染占位），且只在页内段落间接龙——
/// 页文本永不带首尾分隔符。
fn paginate_chapter(text: &str, budget: usize) -> Vec<String> {
    let budget = budget.max(1);
    let mut pages: Vec<String> = Vec::new();
    let mut paras: Vec<&str> = Vec::new(); // 在拼页的段落（页文本 = join("\n\n")）
    let mut len: usize = 0; // 在拼页字符数（含段间分隔符）
    for paragraph in text.split("\n\n") {
        if paragraph.is_empty() {
            continue;
        }
        let plen = paragraph.chars().count();
        if plen > budget {
            // 超长段：先冲掉在拼页，再按预算硬切（切点不截断 UTF-8）。
            if !paras.is_empty() {
                pages.push(paras.join("\n\n"));
                paras.clear();
                len = 0;
            }
            let mut rest = paragraph;
            while !rest.is_empty() {
                let take = rest.chars().count().min(budget);
                let byte_end = rest
                    .char_indices()
                    .nth(take)
                    .map(|(index, _)| index)
                    .unwrap_or(rest.len());
                pages.push(rest[..byte_end].to_string());
                rest = &rest[byte_end..];
            }
            continue;
        }
        // 整段入页判据：len + 段间分隔（2）+ 本段 ≤ budget，放不下先冲页。
        let sep = if paras.is_empty() { 0 } else { 2 };
        if len + sep + plen > budget {
            pages.push(paras.join("\n\n"));
            paras.clear();
            len = 0;
        }
        paras.push(paragraph);
        len += sep + plen;
    }
    if !paras.is_empty() {
        pages.push(paras.join("\n\n"));
    }
    pages
}

/// 整书分页（doc 章节序 = layout chapter 序号）。
pub fn paginate_book(doc: &EpubDoc, budget: usize) -> BookLayout {
    let mut pages: Vec<PageView> = Vec::new();
    let mut chapter_starts: Vec<usize> = Vec::new();
    for (chapter, content) in doc.chapters.iter().enumerate() {
        chapter_starts.push(pages.len());
        for text in paginate_chapter(&content.text, budget.max(1)) {
            pages.push(PageView { chapter, text });
        }
    }
    chapter_starts.push(pages.len()); // 哨兵=总页数
    BookLayout {
        pages,
        chapter_starts,
    }
}

impl BookLayout {
    /// 总页数。
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// 章数（哨兵前一格）。
    pub fn chapter_count(&self) -> usize {
        self.chapter_starts.len().saturating_sub(1)
    }

    /// 页 → 章（越界钳到末章；空书 0）。
    pub fn chapter_of(&self, page: usize) -> usize {
        let page = page.min(self.pages.len().saturating_sub(1));
        let mut chapter = 0;
        for (index, start) in self.chapter_starts.iter().enumerate() {
            if *start > page {
                break;
            }
            chapter = index;
        }
        chapter
    }

    /// 章 → 首页（越界钳）。
    pub fn first_page_of_chapter(&self, chapter: usize) -> usize {
        let last = self.chapter_count().saturating_sub(1);
        self.chapter_starts[chapter.min(last)]
    }

    /// 章尾页（下一章首页 -1；末章=总页数-1）。
    pub fn last_page_of_chapter(&self, chapter: usize) -> usize {
        let next = (chapter + 1).min(self.chapter_count());
        self.chapter_starts[next].saturating_sub(1)
    }
}

/// 重排定位：按章 + 页首锚前缀找回页号（FM-BOO-12 重排不丢位置；锚失配回落
/// 该章首页）。锚比到锚自身长度（页短于锚时按页长截锚比）——末页/短页同样
/// 可命中，不做定长全等。
pub fn locate_page(layout: &BookLayout, chapter: usize, anchor: &str) -> usize {
    let start = layout.first_page_of_chapter(chapter);
    let end = layout.last_page_of_chapter(chapter);
    let anchor: String = anchor.chars().take(ANCHOR_CHARS).collect();
    let anchor_len = anchor.chars().count();
    if anchor_len > 0 {
        let last = end.min(layout.page_count().saturating_sub(1));
        let found = layout
            .pages
            .iter()
            .enumerate()
            .skip(start)
            .take(last.saturating_sub(start) + 1)
            .find(|(_, page)| {
                let candidate: String = page.text.chars().take(anchor_len).collect();
                candidate == anchor
            })
            .map(|(index, _)| index);
        if let Some(page) = found {
            return page;
        }
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::epub::{EpubChapter, EpubDoc};

    fn doc_of(chapters: &[(&str, &str)]) -> EpubDoc {
        EpubDoc {
            title: String::new(),
            author: String::new(),
            chapters: chapters
                .iter()
                .map(|(title, text)| EpubChapter {
                    title: (*title).to_string(),
                    text: (*text).to_string(),
                })
                .collect(),
            toc: Vec::new(),
        }
    }

    fn typography() -> Typography {
        Typography::default()
    }

    #[test]
    fn chars_per_page_scales_with_viewport_and_typography() {
        let t = typography();
        let small = chars_per_page(
            &t,
            18.0,
            &Viewport {
                width_px: 800.0,
                height_px: 600.0,
            },
        );
        let big = chars_per_page(
            &t,
            30.0,
            &Viewport {
                width_px: 800.0,
                height_px: 600.0,
            },
        );
        assert!(small > big, "字号越大预算越小：{small} vs {big}");
        let wide = chars_per_page(
            &t,
            18.0,
            &Viewport {
                width_px: 1600.0,
                height_px: 600.0,
            },
        );
        assert!(wide > small, "视口越宽预算越大");
        let loose = Typography {
            line_height: 2.0,
            ..typography()
        };
        assert!(
            chars_per_page(
                &loose,
                18.0,
                &Viewport {
                    width_px: 800.0,
                    height_px: 600.0
                }
            ) < small,
            "行距越大页预算越小"
        );
        let wide_margin = Typography {
            margin: 0.25,
            ..typography()
        };
        assert!(
            chars_per_page(
                &wide_margin,
                18.0,
                &Viewport {
                    width_px: 800.0,
                    height_px: 600.0
                }
            ) < small,
            "边距越大页预算越小"
        );
    }

    #[test]
    fn chars_per_page_never_zero_on_degenerate_viewport() {
        let t = typography();
        assert_eq!(
            chars_per_page(
                &t,
                32.0,
                &Viewport {
                    width_px: 0.0,
                    height_px: 0.0
                }
            ),
            1
        );
    }

    #[test]
    fn pagination_splits_by_budget_and_keeps_paragraphs() {
        let doc = doc_of(&[("c1", "段一。\n\n段二。\n\n段三。")]);
        let layout = paginate_book(&doc, 4);
        assert_eq!(layout.pages.len(), 3, "每段一页（预算 4 字符）");
        assert_eq!(layout.pages[0].text, "段一。");
        assert_eq!(layout.pages[2].text, "段三。");
        assert!(layout.pages.iter().all(|p| p.chapter == 0));
        assert_eq!(layout.chapter_starts, vec![0, 3], "哨兵=总页数");
        // 段间分隔符计入预算：3+2+3=8 ≤ 8 → 同页接龙且不带首尾分隔符。
        let joined = doc_of(&[("c1", "段一。\n\n段二。")]);
        let layout2 = paginate_book(&joined, 8);
        assert_eq!(layout2.pages.len(), 1);
        assert_eq!(layout2.pages[0].text, "段一。\n\n段二。");
        // 7 < 8（3+2+3）→ 拆两页。
        let layout3 = paginate_book(&joined, 7);
        assert_eq!(layout3.pages.len(), 2);
        assert_eq!(layout3.pages[0].text, "段一。");
        assert_eq!(layout3.pages[1].text, "段二。");
    }

    #[test]
    fn long_paragraph_hard_splits_on_char_boundary() {
        let doc = doc_of(&[("c1", "一二三四五六七八九十")]);
        let layout = paginate_book(&doc, 4);
        assert_eq!(layout.pages.len(), 3);
        assert_eq!(layout.pages[0].text, "一二三四");
        assert_eq!(layout.pages[2].text, "九十");
    }

    #[test]
    fn multi_chapter_layout_maps_pages_and_chapters() {
        let doc = doc_of(&[("甲", "第一段。"), ("乙", "第二段。")]);
        let layout = paginate_book(&doc, 4);
        assert_eq!(layout.page_count(), 2);
        assert_eq!(layout.chapter_count(), 2);
        assert_eq!(layout.chapter_starts, vec![0, 1, 2]);
        assert_eq!(layout.chapter_of(0), 0);
        assert_eq!(layout.chapter_of(1), 1);
        assert_eq!(layout.chapter_of(99), 1, "越界钳末章");
        assert_eq!(layout.first_page_of_chapter(1), 1);
        assert_eq!(layout.last_page_of_chapter(0), 0);
        assert_eq!(layout.last_page_of_chapter(1), 1);
    }

    #[test]
    fn locate_page_finds_anchor_and_falls_back_to_chapter_start() {
        let doc = doc_of(&[("甲", "aaaaaaaaaa\n\nbbbbbbbbbb\n\ncccccccccc")]);
        let layout = paginate_book(&doc, 5);
        // 每 5 字符一页：p0/p1=aaaaa、p2/p3=bbbbb、p4/p5=ccccc。
        let page = locate_page(&layout, 0, "bbbb");
        assert_eq!(page, 2, "锚按自身长度比到页首前缀（短页不失配）");
        assert!(layout.pages[page].text.starts_with("bbbb"));
        // 短锚恰等于页全串亦可命中（末页/短尾页场景）。
        assert_eq!(locate_page(&layout, 0, "ccccc"), 4);
        // 锚失配 → 回落章首页。
        assert_eq!(locate_page(&layout, 0, "zzzz"), 0);
    }

    #[test]
    fn empty_book_has_sane_layout() {
        let doc = doc_of(&[]);
        let layout = paginate_book(&doc, 100);
        assert_eq!(layout.page_count(), 0);
        assert_eq!(layout.chapter_count(), 0);
        assert_eq!(layout.chapter_of(0), 0);
    }
}
