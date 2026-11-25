//! conflicts 子命令的人读报告渲染。

use std::path::Path;

use crate::model::{Member, RuleReport};

/// 渲染 conflicts 报告：每断言一行 PASS/FAIL，FAIL 附 成员/对象/规则号/原因 明细。
pub fn render(root: &Path, members: &[Member], reports: &[RuleReport]) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("xtask conflicts — 工作区 {}", root.display()));
    let roster: Vec<String> = members
        .iter()
        .map(|m| {
            format!(
                "{}({})",
                m.name.trim_start_matches("hermitix-"),
                m.kind.label()
            )
        })
        .collect();
    lines.push(format!("成员 {} 个：{}", members.len(), roster.join(", ")));
    lines.push(String::new());

    let mut total = 0usize;
    for r in reports {
        if r.passed() {
            lines.push(format!("[PASS] {} {}", r.id, r.title));
            continue;
        }
        total += r.violations.len();
        lines.push(format!(
            "[FAIL] {} {} — 违规 {} 条",
            r.id,
            r.title,
            r.violations.len()
        ));
        for x in &r.violations {
            lines.push(format!(
                "       - 成员={} 对象={} 规则={} 原因={}",
                x.member, x.subject, x.rule, x.reason
            ));
        }
    }

    lines.push(String::new());
    lines.push(format!(
        "结果：{}（断言 {} 条，违规 {} 条）",
        if total == 0 { "PASS" } else { "FAIL" },
        reports.len(),
        total
    ));
    lines.join("\n") + "\n"
}
