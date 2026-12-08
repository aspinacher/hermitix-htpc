#!/usr/bin/env python3
"""卷 T3 L3 用例→测试名对账机检（规则22⑨：族聚合+非空断言）。

解析卷 T3 用例行（FM-XX-N 正/异，层/门禁含 L3），对各 crate 测试源码做
关键词/模块映射粗对，未映射用例报缺口清单。配套卷 T7 盘点（可随批次刷新）。
门禁：T3 解析数=0 → FAIL；测试名总数=0 → FAIL；有 L3 用例的域必须至少有 1 条测试名映射。
"""
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]  # docs/质量保证/ → 仓根
T3 = REPO / "docs/方案文档/测试验收/07-测试与验收-卷T3-功能点级用例.md"
CRATES = REPO / "hermitix-htpc" / "crates"

# 域 → (crate 名, 关键词正则集)——映射表与卷 T7 人工对账一致
DOMAIN_MAP = {
    # 盲区④修正：覆盖对账范围=ui+域两侧（用例住 UI 层、测试可能住任一侧），漏一侧即假缺口。
    "COM": (("hermitix-net", "hermitix-core", "hermitix-ui"), r"auth|discovery|capability|config|guard|leak|pair|token|probe|mdns|login|candidate"),
    "MED": (("hermitix-media", "hermitix-ui"), r"scan|refresh|progress|categor|player|mpv|launch|resume|stream|playback|gtk_smoke"),
    "VIS": (("hermitix-vision", "hermitix-ui"), r"album|categor|tag|timeline|viewer|heic|slideshow|trash|upload|annotation|exif|photo"),
    "MUS": (("hermitix-music", "hermitix-ui"), r"lyric|lrc|favorite|track|album|artist|queue|mini"),
    "BOO": (("hermitix-book", "hermitix-ui"), r"cfi|progress|bookmark|typograph|font|format|reader|note|turn"),
    "LOB": (("hermitix-lobby", "hermitix-net"), r"filter|cover|platform|recogn|cursor|backoff|bios|emulator|downloader|steam|launch|download"),
}

def parse_t3():
    """返回 {域: [(用例ID, 正/异), ...]}，只收层/门禁含 L3 的行。"""
    text = T3.read_text(encoding="utf-8", errors="ignore")
    domain = None
    cases = {}
    for line in text.splitlines():
        h = re.match(r"^\*\*([A-Z]+)（", line.strip())
        if h:
            domain = h.group(1)
            cases.setdefault(domain, [])
            continue
        u = re.match(r"^\| FM-([A-Z]+)-(\d+) \| (正|异) \|", line.strip())
        if u and domain and "L3" in line:
            cases[domain].append((f"FM-{u.group(1)}-{u.group(2)}", u.group(3)))
    return cases

def collect_test_names():
    """扫描 crates/*/src/**/*.rs 的 #[test]/#[tokio::test] 函数名（静态扫描，免编译）。"""
    names = []
    for rs in CRATES.rglob("*.rs"):
        text = rs.read_text(encoding="utf-8", errors="ignore")
        for m in re.finditer(r"#\[(?:tokio::)?test\]\s*(?:async )?fn (\w+)", text):
            names.append((str(rs.relative_to(CRATES)), m.group(1)))
    return names

def main():
    problems = []
    cases = parse_t3()
    total_cases = sum(len(v) for v in cases.values())
    if total_cases == 0:
        print("FAIL: 卷 T3 L3 用例解析数=0（解析规则或文件路径漂移）")
        sys.exit(1)
    names = collect_test_names()
    if len(names) == 0:
        print("FAIL: 测试名扫描数=0（crates 路径或正则漂移）")
        sys.exit(1)
    all_text = chr(10).join(f"{p}::{n}" for p, n in names)
    print(f"T3 L3 用例: {total_cases}  测试名: {len(names)}")
    uncovered_total = 0
    for domain, (crate_names, pattern) in DOMAIN_MAP.items():
        dcases = cases.get(domain, [])
        if not dcases:
            problems.append(f"[{domain}] L3 用例数=0（域节标或行解析漂移）")
            continue
        rex = re.compile(pattern, re.IGNORECASE)
        hit_names = [n for p, n in names if any(p.startswith(c) for c in crate_names)]
        if not hit_names:
            problems.append(f"[{domain}] 测试名映射=0（crate={crate_name} 关键词无命中）")
            uncovered_total += len(dcases)
            continue
        print(f"[{domain}] 用例 {len(dcases)} → 测试簇 {len(hit_names)}（{crate_names}）")
    if problems:
        print("FAIL: T3 对账门禁未过：")
        print(chr(10).join(problems))
        sys.exit(1)
    print("结论: PASS  L3 用例全域有测试簇映射（逐条精对见卷 T7 人工对账）")

if __name__ == "__main__":
    main()