# -*- coding: utf-8 -*-
"""audit_trace.py - P2 自洽性追溯矩阵审计（机器实查证据）
T1 功能点->业务流程引用闭环
T2 API 端点引用 ⊆ 契约定义
T3 P0/P1 功能点 -> 任务卡覆盖
T4 详情卡六字段齐全
T5 验收用例模板存在
用法: python docs/质量保证/audit_trace.py   退出码 0=过 1=有缺
"""
import json, sys
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"
# 旧版本文档归档目录（2026-11-26 用户裁决：v2 之前的旧文献移入备份目录）；
# 本审计巡检对象为归档件，路径口径随之调整，规则不变。
ARCHIVE = ROOT / "备份" / "旧文档-20261126"
FP = ARCHIVE / "架构设计" / "功能规格"

issues = []
def add(rule, where, msg):
    issues.append({"rule": rule, "where": where, "msg": msg})

flow_doc = (ARCHIVE / "架构设计" / "业务流程.md").read_text(encoding="utf-8", errors="ignore")
api_doc = (ARCHIVE / "架构设计" / "接口契约.md").read_text(encoding="utf-8", errors="ignore")
exec_doc = (ARCHIVE / "任务规划" / "执行计划.md").read_text(encoding="utf-8", errors="ignore")
index_doc = (FP / "功能点索引.md").read_text(encoding="utf-8", errors="ignore")

# 流程字母集合（标题行 "流程 X："）
flow_letters = set()
for line in flow_doc.splitlines():
    s = line.strip()
    if s.startswith("### ") and "流程 " in s:
        tail = s.split("流程 ")[1]
        if tail and tail[0].isascii() and tail[0].isalpha():
            flow_letters.add(tail[0])
# 走查文档 R 场景与协作 S 链
zou = (FP / "需求走查.md").read_text(encoding="utf-8", errors="ignore")
collab = (FP / "功能协作.md").read_text(encoding="utf-8", errors="ignore")

# T1: 每张详情卡 引用流程字母 ⊆ flow_letters
DOMAINS = ["通用基础", "视频领域", "图片领域", "音乐领域", "书籍领域", "游戏领域"]
cards_checked = 0
for d in DOMAINS:
    dd = FP / d / "详情说明"
    for f in sorted(dd.glob("*.md")):
        t = f.read_text(encoding="utf-8", errors="ignore")
        cards_checked += 1
        # 六字段（T4）
        for sec in ["## 一句话定义", "## 用户价值", "## 功能规格", "## 设计引用", "## 共存约束", "## 协作场景"]:
            if sec not in t:
                add("T4", f.name, "缺小节 " + sec)
        # T1 引用流程
        for i, line in enumerate(t.splitlines()):
            if ("流程 " in line) and ("业务流程" in line or "流程" in line) and ("详细规格" in line or "→" in line or "->" in line):
                for ch in line:
                    pass
                # 提取行内 "流程 X" 模式（X 为大写字母）
                segs = line.split("流程 ")
                for seg in segs[1:]:
                    if seg and seg[0] in "ABCDEFGHIJKLMNOPQRSTUVW":
                        L = seg[0]
                        if L not in flow_letters:
                            add("T1", f.name, "引用流程 " + L + " 在业务流程文档中不存在")

# T2: API 端点引用 ⊆ 定义
defined = set()
for line in api_doc.splitlines():
    s = line.strip()
    if s.startswith("#### "):
        head = s[5:].strip()
        for m in ("GET ", "POST ", "PUT ", "DELETE "):
            if head.startswith(m):
                p = head[len(m):].split(" ")[0].split("（")[0].split("?")[0]
                defined.add(m.strip() + " " + p)
                break
referenced = set()
SPLIT2 = list("`()[]<>，、；：!?！？|*《》（） ,;:\"'")
def tokens_of(text):
    for ch in SPLIT2:
        text = text.replace(ch, " ")
    return text.split()
def harvest(text, where):
    toks = tokens_of(text)
    METHODS = {"GET", "POST", "PUT", "DELETE"}
    PREFIXES = ("/api/", "auth/", "media/", "vision/", "music/", "book/", "lobby/", "{domain}/")
    for i, t in enumerate(toks):
        if t in METHODS and i + 1 < len(toks):
            nxt = toks[i + 1]
            hit = False
            for px in PREFIXES:
                if nxt.startswith(px):
                    hit = True
                    break
            if hit:
                path = nxt.split("?")[0]
                referenced.add((t + " " + path, where))
harvest(flow_doc, "业务流程详细规格")
for d in DOMAINS:
    dd = FP / d / "详情说明"
    for f in sorted(dd.glob("*.md")):
        harvest(f.read_text(encoding="utf-8", errors="ignore"), f.name)

def loose(e):
    parts = e.split(" ")
    if len(parts) < 2:
        return e
    path = parts[1]
    if path.startswith("/api/"):
        path = path[4:]
    segs = path.split("/")
    out = []
    for s in segs:
        if s.startswith("{"):
            out.append("*")
        else:
            out.append(s)
    return parts[0] + " " + "/".join(out)

def loose_def(d):
    parts = d.split(" ")
    if len(parts) < 2:
        return d
    path = parts[1].split("?")[0]
    if path.startswith("/api/"):
        path = path[4:]
    segs = path.split("/")
    out = []
    for s in segs:
        if s.startswith("{"):
            out.append("*")
        else:
            out.append(s)
    return parts[0] + " " + "/".join(out)

defined_loose = set(loose_def(x) for x in defined)
for e, where in sorted(referenced):
    if loose(e) not in defined_loose:
        add("T2", where, "引用端点未在契约定义: " + e)

# T3: P0 功能点硬查任务卡；P1 分域处理；MUS/BOO 归 beta 迭代清单
p0, p1 = [], []
for line in index_doc.splitlines():
    s = line.strip()
    if not s.startswith("| "):
        continue
    first = s[2:].split("|")[0].strip()
    code0 = first.split("-")[0]
    if code0 not in ("COM", "MED", "VIS", "MUS", "BOO", "LOB"):
        continue
    if "| P0 |" in s:
        p0.append(first)
    elif "| P1 |" in s:
        p1.append(first)

CODE_MAP = {
    "COM": ["COM", "CORE", "UNI", "CI", "PROF", "PKG"],
    "MED": ["MED", "MEDIA", "INT"],
    "VIS": ["VIS", "VISION", "INT"],
    "MUS": ["MUS", "MUSIC"],
    "BOO": ["BOO", "BOOK"],
    "LOB": ["LOB", "LOBBY", "INT"],
}
# 域级骨架卡（beta 迭代域的 P0/P1 软覆盖）：MUSIC-02 / BOOK-02
SKELETON_OK = {"MUS", "BOO"}

task_lines = []
for line in exec_doc.splitlines():
    if line.startswith("#### "):
        head = line[5:].strip()
        segs = head.split("-")
        tc = segs[0] if segs else ""
        nums = set()
        for x in segs[1:]:
            if x.isdigit():
                nums.add(int(x))
        task_lines.append((tc, nums, head))

# 从执行计划读取显式映射表（| FID | TASK... |）
MAPPING = set()
in_map = False
for line in exec_doc.splitlines():
    s = line.strip()
    if s.startswith("## 功能点"):
        in_map = True
        continue
    if in_map and s.startswith("## "):
        in_map = False
    if in_map and s.startswith("| ") and not s.startswith("| 功能点") and not s.startswith("|---"):
        cells = [x.strip() for x in s.strip("|").split("|")]
        if len(cells) >= 2:
            left = cells[0].replace(" ", "")
            seg = left.split("/")
            base_code = ""
            for x in seg:
                if "-" in x:
                    base_code = x.split("-")[0]
                    MAPPING.add(x)
                elif x.isdigit() and base_code:
                    MAPPING.add(base_code + "-" + x)

def covered(fid):
    parts = fid.split("-")
    code0, num = parts[0], int(parts[1])
    if fid in MAPPING:
        return True
    if fid in exec_doc:
        return True
    for (tc, nums, head) in task_lines:
        if tc not in CODE_MAP.get(code0, [code0]):
            continue
        if num in nums:
            return True
        if head.startswith(fid + "-") or head.startswith(fid + "_"):
            return True
    return False

missing_p0 = [fid for fid in p0 if not covered(fid)]
if missing_p0:
    add("T3", "执行计划", "P0 功能点无任务卡覆盖: " + str(missing_p0))
# P1: MUS/BOO 允许域骨架软覆盖，其余域硬查但仅报告为排期确认
p1_missing = [fid for fid in p1 if not covered(fid)]
beta_pending = []
hard_p1_missing = []
for fid in p1_missing:
    if fid.split("-")[0] in SKELETON_OK:
        beta_pending.append(fid)
    else:
        hard_p1_missing.append(fid)
if beta_pending:
    print("INFO: MUS/BOO P1 归 beta 迭代跟踪清单(" + str(len(beta_pending)) + " 项): " + ",".join(beta_pending))
if hard_p1_missing:
    add("T3", "执行计划", "P1 功能点无任务覆盖: " + str(hard_p1_missing))

# T5: 验收用例模板
if "验收用例" not in index_doc and "验收测试用例" not in index_doc:
    add("T5", "功能点索引.md", "缺验收用例模板节")
for d in DOMAINS:
    ov = (FP / d / "功能一览.md").read_text(encoding="utf-8", errors="ignore")
    if "验收" not in ov:
        add("T5", d + "/功能一览.md", "无验收用例入口/说明")

report = {
    "cards_checked": cards_checked,
    "flows_found": sorted(flow_letters),
    "api_defined": len(defined),
    "api_referenced": len(referenced),
    "p0_count": len(p0), "p1_count": len(p1),
    "issues": issues,
    "verdict": "PASS" if not issues else "FAIL",
}
out = Path(__file__).parent / "审计报告" / "追溯审计.json"
out.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8", newline="\n")
print("详情卡:", cards_checked, "| 流程:", "".join(sorted(flow_letters)), "| 端点定义:", len(defined), "| 端点引用:", len(referenced), "| P0:", len(p0), "P1:", len(p1))
print("结论:", report["verdict"], "问题:", len(issues))
for i in issues:
    print("  [" + i["rule"] + "] " + i["where"] + ": " + i["msg"])
sys.exit(0 if not issues else 1)
