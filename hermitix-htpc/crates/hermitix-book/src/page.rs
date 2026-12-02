//! page（M7-d）：阅读分页派生（BOO-12 排版 + BOO-13 翻页的页模型）。
//!
//! 契约锚点：05 §368「阅读器：沉浸全屏 + 工具栏自动隐藏；Aa 排版面板四旋钮
//! （字号 12~32px clamp、行距 1.2~2.0、边距 0~0.25、主题 light/dark/sepia）×
//! 全局 font_scale 叠加；翻页三方式……书签/目录抽屉/进度条」；05 §143
//! `clamp(book.font_size × font_scale, 12, 32)`（行距/边距不乘全局）。
//!
//! 施工展开口径：
//! - **宽度预算分页（P-BOO-12 销项后口径）**：真实排版需 Pango 文本测量
//!   （GTK TextView 布局），归 ui 层渲染面；本模块提供**确定性、可单测**的
//!   页模型：页容量以 em（= 字号宽）为单位推导（每行可容 em 宽 × 每页行数，
//!   与文本无关恒等式）；文本消耗按每字符宽窄权重累加（CJK/全角 1em、
//!   拉丁/半角 0.5em，EastAsianWidth W/F 口径 + 中文常用 ambiguous 标点）。
//!   段落优先整段入页、超预算单段按 em 步进硬切（不切断 UTF-8 序列）。
//!   v1 混合系数 0.85 一视同仁的字符口径作废（CJK 书页过满/拉丁书页过空）。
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

/// 宽字符（CJK/全角）推进系数：1em（约等于字号宽；EastAsianWidth W/F 口径
/// 含 CJK 表意/假名/谚文/全角标点 + 中文常用 ambiguous「弯引号/省略号」）。
pub const WIDE_ADVANCE_EM: f32 = 1.0;

/// 窄字符（拉丁/数字/半角标点/空白）推进系数：0.5em（约半个字号宽）。
pub const NARROW_ADVANCE_EM: f32 = 0.5;

/// 页内段落间接龙分隔符 `\n\n` 的渲染占位（两个窄字符）。
pub const PARA_SEP_EM: f32 = 2.0 * NARROW_ADVANCE_EM;

/// 单字符推进宽度（em）。宽字符区间表：CJK 统一表意/扩展 A/兼容表意、
/// 平假名、片假名、谚文音节、CJK 符号标点（含全角空格）、全角半角形式、
/// 中文常用 ambiguous 标点（弯引号、省略号）；其余按窄计。区间表为排版
/// 度量域常量（同 FONT_SIZE_MIN 族；无外部配置面——书籍排版度量非用户
/// 可配项）。
pub fn advance_em(ch: char) -> f32 {
    let code = ch as u32;
    let wide = matches!(code,
        0x3000..=0x303F   // CJK 符号标点（含全角空格）
        | 0x3040..=0x30FF // 平假名/片假名
        | 0x3400..=0x4DBF // CJK 扩展 A+
        | 0x4E00..=0x9FFF // CJK 统一表意
        | 0xAC00..=0xD7AF // 谚文音节
        | 0xF900..=0xFAFF // CJK 兼容表意
        | 0xFF01..=0xFF60 // 全角 ASCII/假名形式区
        | 0xFFE0..=0xFFE6 // 全角符号/货币/括号
        | 0x2018 | 0x2019 // 弯单引号（中文排印按全角）
        | 0x201C | 0x201D // 弯双引号
        | 0x2026          // 省略号
    );
    if wide {
        WIDE_ADVANCE_EM
    } else {
        NARROW_ADVANCE_EM
    }
}

/// 文本推进宽度（em；段间分隔符不计）。
pub fn text_em(text: &str) -> f32 {
    text.chars().map(advance_em).sum()
}

/// 每页 em 预算（05 §2.3 clamp 公式的预算半：effective 字号由调用方按全局
/// font_scale 叠加后传入；边距 knob 同时压缩宽高两向）。
///
/// em 口径 = 与文本无关的容量恒等式：每行可容 em 宽 `floor(usable_w / px)`
/// × 每页行数 `floor(usable_h / (px × line_height))`；0.5/1.0 权重在 f32
/// 内可精确表示（2 的幂分式），页级累加无浮点漂移。
pub fn em_per_page(t: &Typography, effective_font_px: f32, viewport: &Viewport) -> f32 {
    let usable_w = (viewport.width_px * (1.0 - 2.0 * t.margin)).max(0.05);
    let usable_h = (viewport.height_px * (1.0 - 2.0 * t.margin)).max(0.05);
    let px = effective_font_px.max(0.05);
    let em_per_line = (usable_w / px).floor().max(1.0);
    let lines_per_page = (usable_h / (px * t.line_height)).floor().max(1.0);
    (em_per_line * lines_per_page).clamp(1.0, 20_000.0)
}

/// 超预算长段按 em 步进硬切：冲掉在拼页后逐段切至预算内分页，切点不截断
/// UTF-8 序列（切点恒为字符边界）。
fn paginate_chapter(text: &str, budget_em: f32) -> Vec<String> {
    let budget_em = budget_em.max(1.0);
    let mut pages: Vec<String> = Vec::new();
    let mut paras: Vec<&str> = Vec::new(); // 在拼页的段落（页文本 = join("\n\n")）
    let mut len_em: f32 = 0.0; // 在拼页宽度（em；含段间分隔符）
    for paragraph in text.split("\n\n") {
        if paragraph.is_empty() {
            continue;
        }
        let p_em = text_em(paragraph);
        if p_em > budget_em {
            // 超预算段：先冲掉在拼页，再按 em 步进硬切（不切断 UTF-8）。
            if !paras.is_empty() {
                pages.push(paras.join("\n\n"));
                paras.clear();
                len_em = 0.0;
            }
            let mut rest = paragraph;
            while !rest.is_empty() {
                let (page_text, tail) = hard_split_em(rest, budget_em);
                pages.push(page_text.to_string());
                rest = tail;
            }
            continue;
        }
        // 整段入页判据：len_em + 段间分隔 + 本段 ≤ budget，放不下先冲页。
        let sep_em = if paras.is_empty() { 0.0 } else { PARA_SEP_EM };
        if len_em + sep_em + p_em > budget_em {
            pages.push(paras.join("\n\n"));
            paras.clear();
            len_em = 0.0;
        }
        paras.push(paragraph);
        len_em += sep_em + p_em;
    }
    if !paras.is_empty() {
        pages.push(paras.join("\n\n"));
    }
    pages
}

/// 按 em 预算切段头：取使累计 em ≤ budget 的最大字符前缀（字符边界）。
/// budget ≥ 1em 时首字符必可容（最大 advance=1em）；畸形小预算防御兜底。
fn hard_split_em(paragraph: &str, budget_em: f32) -> (&str, &str) {
    let mut acc_em = 0.0f32;
    let mut cut = 0usize; // 字节切点
    for (index, ch) in paragraph.char_indices() {
        let next = acc_em + advance_em(ch);
        if next > budget_em {
            break;
        }
        acc_em = next;
        cut = index + ch.len_utf8();
    }
    if cut == 0 {
        // budget < 最大单字宽度（仅畸形输入可达）：至少切 1 字防死循环。
        let (first, ch) = paragraph.char_indices().next().expect("调用方保证段非空");
        cut = first + ch.len_utf8();
    }
    paragraph.split_at(cut)
}

/// 整书分页（doc 章节序 = layout chapter 序号）。
pub fn paginate_book(doc: &EpubDoc, budget_em: f32) -> BookLayout {
    let mut pages: Vec<PageView> = Vec::new();
    let mut chapter_starts: Vec<usize> = Vec::new();
    for (chapter, content) in doc.chapters.iter().enumerate() {
        chapter_starts.push(pages.len());
        for text in paginate_chapter(&content.text, budget_em) {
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
    fn em_per_page_scales_with_viewport_and_typography() {
        let t = typography();
        let small = em_per_page(
            &t,
            18.0,
            &Viewport {
                width_px: 800.0,
                height_px: 600.0,
            },
        );
        let big = em_per_page(
            &t,
            30.0,
            &Viewport {
                width_px: 800.0,
                height_px: 600.0,
            },
        );
        assert!(small > big, "字号越大预算越小：{small} vs {big}");
        let wide = em_per_page(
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
            em_per_page(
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
            em_per_page(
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
    fn em_per_page_never_zero_on_degenerate_viewport() {
        let t = typography();
        assert_eq!(
            em_per_page(
                &t,
                32.0,
                &Viewport {
                    width_px: 0.0,
                    height_px: 0.0
                }
            ),
            1.0
        );
    }

    #[test]
    fn advance_em_classifies_wide_and_narrow() {
        // 宽字符族：CJK 表意/假名/谚文/全角标点/弯引号/省略号。
        for ch in "中文漢字あア한，。！「」『』（）“”‘’…".chars() {
            assert_eq!(advance_em(ch), 1.0, "{ch:?} 应按宽字符 1em 计");
        }
        // 窄字符族：拉丁/数字/半角标点/空白/换行。
        for ch in "abcXYZ 0123 .,!?\t".chars() {
            assert_eq!(advance_em(ch), 0.5, "{ch:?} 应按窄字符 0.5em 计");
        }
        // 文本宽度 = 逐字符累加（「中文 abc」= 2 + 3×0.5 = 3.5em）。
        assert_eq!(text_em("中文 abc"), 4.0);
    }

    #[test]
    fn pagination_splits_by_em_budget_and_keeps_paragraphs() {
        // CJK 段「段一。」= 3em（宽字符 1em/字）。
        let doc = doc_of(&[("c1", "段一。\n\n段二。\n\n段三。")]);
        let layout = paginate_book(&doc, 4.0);
        assert_eq!(layout.pages.len(), 3, "每段一页（预算 4em）");
        assert_eq!(layout.pages[0].text, "段一。");
        assert_eq!(layout.pages[2].text, "段三。");
        assert!(layout.pages.iter().all(|p| p.chapter == 0));
        assert_eq!(layout.chapter_starts, vec![0, 3], "哨兵=总页数");
        // 段间分隔符计入预算：3 + 1（\n\n 两窄字符）+ 3 = 7em ≤ 8 → 同页接龙。
        let joined = doc_of(&[("c1", "段一。\n\n段二。")]);
        let layout2 = paginate_book(&joined, 8.0);
        assert_eq!(layout2.pages.len(), 1);
        assert_eq!(layout2.pages[0].text, "段一。\n\n段二。");
        // 预算 6em：7 > 6 → 拆两页。
        let layout3 = paginate_book(&joined, 6.0);
        assert_eq!(layout3.pages.len(), 2);
        assert_eq!(layout3.pages[0].text, "段一。");
        assert_eq!(layout3.pages[1].text, "段二。");
    }

    #[test]
    fn mixed_script_budget_counts_width_not_chars() {
        // 混合段判据按 em：拉丁 4 字（2em）+ 分隔（1em）+ CJK 4 字（4em）= 7em。
        let doc = doc_of(&[("c1", "abcd\n\n中文四字")]);
        assert_eq!(paginate_book(&doc, 7.0).pages.len(), 1, "7em 恰可同页");
        assert_eq!(
            paginate_book(&doc, 6.5).pages.len(),
            2,
            "差 0.5em 即拆页（旧 0.85em 混合口径会把 7 拉丁字符判成 5.95em 假同页）"
        );
    }

    #[test]
    fn long_paragraph_hard_splits_on_char_boundary() {
        // 10 CJK = 10em，预算 4em → 切 4/4/2（切点不截断 UTF-8）。
        let doc = doc_of(&[("c1", "一二三四五六七八九十")]);
        let layout = paginate_book(&doc, 4.0);
        assert_eq!(layout.pages.len(), 3);
        assert_eq!(layout.pages[0].text, "一二三四");
        assert_eq!(layout.pages[2].text, "九十");
        // 长拉丁段：0.5em/字，预算 3em → 每页 6 字。
        let latin = doc_of(&[("c1", "abcdefghijkl")]);
        let layout = paginate_book(&latin, 3.0);
        assert_eq!(layout.pages.len(), 2, "12 窄字 = 6em → 两页各 6 字");
        assert_eq!(layout.pages[0].text, "abcdef");
    }

    #[test]
    fn cjk_and_latin_fill_budget_differently() {
        // 同书同排版：纯 CJK 章 1em/字 vs 纯拉丁 0.5em/字，页容量按 em 守恒。
        let cjk: String = "字".repeat(560);
        let latin = "a".repeat(560);
        let doc = doc_of(&[("cjk", &cjk), ("latin", &latin)]);
        // 800×600 / px18 / line_height1.6 / margin0.1 → 每页 35em×16行=560em。
        let t = typography();
        let budget = em_per_page(
            &t,
            18.0,
            &Viewport {
                width_px: 800.0,
                height_px: 600.0,
            },
        );
        assert_eq!(budget, 560.0);
        let layout = paginate_book(&doc, budget);
        // CJK 560 字 = 560em → 恰一页；拉丁 560 字 = 280em → 同页（半页余量）。
        assert_eq!(layout.pages.len(), 2, "两章各占一页（拉丁章半满）");
        assert_eq!(
            layout.pages[0].text.len(),
            560 * 3,
            "CJK 页 UTF-8 三字节/字"
        );
        assert_eq!(text_em(&layout.pages[0].text), 560.0);
    }

    #[test]
    fn multi_chapter_layout_maps_pages_and_chapters() {
        let doc = doc_of(&[("甲", "第一段。"), ("乙", "第二段。")]);
        let layout = paginate_book(&doc, 4.0);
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
        let layout = paginate_book(&doc, 3.0);
        // em 口径：'a'=0.5em/字 → 10 拉丁字=5em > 预算 3em 硬切；每页 6 字（p0=aaaaaa、p1=aaaa、p2=bbbbbb、p3=bbbb、p4=cccccc、p5=cccc）。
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
        let layout = paginate_book(&doc, 100.0);
        assert_eq!(layout.page_count(), 0);
        assert_eq!(layout.chapter_count(), 0);
        assert_eq!(layout.chapter_of(0), 0);
    }
}
