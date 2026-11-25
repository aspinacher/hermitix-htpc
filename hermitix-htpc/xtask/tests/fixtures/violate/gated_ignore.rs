// fixture：禁跳扫描违例样本（violate/ 目录）。
// 预期违例：ruleA x2（裸 ignore 属性）+ ruleB x1（同行含 skip 与网络关键词）。

// ruleA：裸 ignore 属性，无白名单标记
#[test]
#[ignore]
fn bare_ignore_is_red() {}

// ruleA：ignore 原因提及 network，仍无白名单标记
#[test]
#[ignore = "network unreachable"]
fn network_ignore_is_red() {}

// ruleB：同行含 skip 与网络关键词
// skip: 服务端不可达时跳过本用例
#[test]
fn backend_dependent_case() {}
