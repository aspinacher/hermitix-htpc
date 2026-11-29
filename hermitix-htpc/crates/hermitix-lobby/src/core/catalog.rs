//! 目录中心 C2c：批量导入 CSV 行解析（纯函数，无 IO/UI 依赖）。
//! 行格式：标题,简介,发售日,封面URL —— 容忍双引号包裹（行内逗号、"" 转义）、空行与多余空格；
//! 发售日非法 → 置空不报错（P6）；标题为空的行跳过；多余字段忽略。

/// 单行解析结果（空串 = 未提供）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogGameRow {
    pub title: String,
    pub summary: String,
    pub release_date: String,
    pub cover_url: String,
}

/// 解析多行文本 → 目录行（空行/全空白行跳过；标题为空的行跳过）。
pub fn parse_catalog_lines(text: &str) -> Vec<CatalogGameRow> {
    let mut out = Vec::new();
    for line in text.lines() {
        let fields = split_csv_line(line);
        let title = fields.first().map(|s| s.trim()).unwrap_or("");
        if title.is_empty() {
            continue;
        }
        let release_date = fields
            .get(2)
            .map(|s| normalize_release_date(s.trim()))
            .unwrap_or_default();
        out.push(CatalogGameRow {
            title: title.to_string(),
            summary: fields.get(1).map(|s| s.trim()).unwrap_or("").to_string(),
            release_date,
            cover_url: fields.get(3).map(|s| s.trim()).unwrap_or("").to_string(),
        });
    }
    out
}

/// RFC4180 简化实现：双引号包裹字段（内部逗号原样保留、"" 转义为一个引号），无引号字段原样。
fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == ',' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur);
    fields
}

/// 发售日归一：仅接受 YYYY-MM-DD（真实闰年校验），非法 → 空串（不报错）。
fn normalize_release_date(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return String::new();
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(|c| c.is_ascii_digit());
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return String::new();
    }
    let year: u32 = s[0..4].parse().unwrap_or(0);
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..10].parse().unwrap_or(0);
    if month == 0 || month > 12 || day == 0 || day > days_in_month(year, month) {
        return String::new();
    }
    s.to_string()
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> Option<CatalogGameRow> {
        parse_catalog_lines(line).into_iter().next()
    }

    #[test]
    fn parses_basic_row() {
        let r = one("塞尔达传说,海拉鲁冒险,2017-03-03,http://c/z.png").unwrap();
        assert_eq!(r.title, "塞尔达传说");
        assert_eq!(r.summary, "海拉鲁冒险");
        assert_eq!(r.release_date, "2017-03-03");
        assert_eq!(r.cover_url, "http://c/z.png");
    }

    #[test]
    fn tolerates_quoted_commas_and_escaped_quotes() {
        let r = one("\"一个,带逗号的标题\",\"说\"\"你好\"\"\",2019-12-20,").unwrap();
        assert_eq!(r.title, "一个,带逗号的标题");
        assert_eq!(r.summary, "说\"你好\"");
        assert_eq!(r.release_date, "2019-12-20");
        assert_eq!(r.cover_url, "");
    }

    #[test]
    fn skips_blank_lines_and_empty_titles() {
        let text = "\n   \n,无标题,2020-01-01,\n\"\",x,,\nMario,,,";
        let rows = parse_catalog_lines(text);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Mario");
        assert_eq!(rows[0].summary, "");
        assert_eq!(rows[0].release_date, "");
    }

    #[test]
    fn invalid_release_dates_become_empty() {
        let bad = [
            "2020-13-01",
            "2020/01/01",
            "明天",
            "20200101",
            "2020-02-30",
            "2021-02-29",
            "",
        ];
        for b in bad {
            let line = format!("T,,{b},");
            let r = one(&line).unwrap();
            assert_eq!(r.release_date, "", "bad date accepted: {b}");
        }
        // 闰年 2 月 29 放行
        assert_eq!(one("T,,2020-02-29,").unwrap().release_date, "2020-02-29");
    }

    #[test]
    fn missing_and_extra_fields_tolerated() {
        let r = one("只有标题").unwrap();
        assert_eq!(r.summary, "");
        assert_eq!(r.release_date, "");
        assert_eq!(r.cover_url, "");
        let rows = parse_catalog_lines("A,B,2020-01-01,C,多余,再多");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].cover_url, "C");
    }

    #[test]
    fn trims_surrounding_spaces() {
        let r = one("  空格标题 ,  简介  ,  2021-06-01 ,  http://c/x.png  ").unwrap();
        assert_eq!(r.title, "空格标题");
        assert_eq!(r.summary, "简介");
        assert_eq!(r.release_date, "2021-06-01");
        assert_eq!(r.cover_url, "http://c/x.png");
    }
}
