#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""proto_contract_check.py - 原型页面 vs 05 1.4 页表 vs 01 功能点编号 对账门禁。

覆盖人工对账盲区（audit_trace/check_docs 只校 md，原型 HTML 编号引用不在其列）：
  G1  原型页数 = 05 表 39 页（P1~P39 唯一，p0 导览元页显式豁免）
  G2  路由 1:1：05 表每条路由在且仅在一个原型页承载；每个非元页恰好承载一条表内路由
  G3  页名对账：data-title vs 05 表页名（白名单别名：登录/配对<->登录配对、时间线<->图片时间线、查看器<->图片查看器）
  G4  编号存在性：原型全文 + 05 表来源列引用的 SC/COM/MED/VIS/MUS/BOO/LOB/PLT 编号均须在 01 卷定义（支持 01~03 区间写法展开）
  G5  泳道计数：shell 7 / media 6 / vision 7 / music 3 / book 3 / lobby 13（05 表尾注口径）

用法：python docs/质量保证/proto_contract_check.py   退出码 0=PASS 1=FAIL
"""
import os
import re
import sys

DOCS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
HTML = os.path.join(DOCS, "原型设计", "界面原型", "交互原型", "index.html")
V05 = os.path.join(DOCS, "方案文档", "前端实现", "05-前端实现详设.md")
V01 = os.path.join(DOCS, "需求文档", "需求功能", "01-需求与功能点详设.md")

META_PID = "P0"  # 流程总览：原型导览元页，不进 05 1.4 路由表（与 05 表计数注同口径）
LANES = {"shell": 7, "media": 6, "vision": 7, "music": 3, "book": 3, "lobby": 13}
ALIAS = {  # route -> (05 表页名, 原型 data-title) 文案消歧差异白名单，逐条登记防蔓延
    "shell.login": ("登录/配对", "登录配对"),
    "vision.timeline": ("时间线", "图片时间线"),
    "vision.viewer": ("查看器", "图片查看器"),
}
ID_PAT = re.compile(r"\b(SC|COM|MED|VIS|MUS|BOO|LOB|PLT)-(\d+)\b")
RANGE_PAT = re.compile(r"\b(SC|COM|MED|VIS|MUS|BOO|LOB|PLT)-(\d{2})~(\d{2})\b")
ROUTE_PAT = re.compile(r"([a-z][a-z0-9]*\.[a-z][a-z0-9]*)\s*·")

fails = []


def fail(tag, msg):
    fails.append("[%s] %s" % (tag, msg))


def expand_ids(text):
    ids = set(m.group(0) for m in ID_PAT.finditer(text))
    for m in RANGE_PAT.finditer(text):
        pre, a, b = m.group(1), int(m.group(2)), int(m.group(3))
        for i in range(a, b + 1):
            ids.add("%s-%02d" % (pre, i))
    return ids


# ---------- 解析 05 1.4 页表 ----------
t05 = open(V05, encoding="utf-8").read()
rows = []  # (页名, 路由, 来源列)
in_table = False
for line in t05.splitlines():
    if line.startswith("| 页面 | 路由 |"):
        in_table = True
        continue
    if in_table:
        if not line.startswith("|"):
            break
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) >= 5 and not set(cells[1]) <= set("-"):
            rows.append((cells[0], cells[1], cells[4]))
table_routes = [r[1] for r in rows]
route_set = set(table_routes)

# ---------- 解析原型 section ----------
html = open(HTML, encoding="utf-8").read()
pages = []  # (id, pid, title, route_tokens, chunk)
for chunk in re.split(r'(?=<section class="page")', html)[1:]:
    m = re.match(r'<section class="page" id="(p\d+)" data-pid="(P\d+)" data-title="([^"]+)"', chunk)
    if m:
        toks = [t for t in ROUTE_PAT.findall(chunk) if t in route_set]
        pages.append((m.group(1), m.group(2), m.group(3), toks, chunk))

# G1 页数与编号
plan_pages = [p for p in pages if p[1] != META_PID]
if len(plan_pages) != len(rows):
    fail("G1", "原型计划页 %d != 05 表 %d 行" % (len(plan_pages), len(rows)))
pids = [p[1] for p in pages]
if len(set(pids)) != len(pids):
    fail("G1", "data-pid 重复: %s" % pids)
if META_PID not in pids:
    fail("G1", "缺少导览元页 %s（若表已改需同步豁免清单）" % META_PID)
if len(pages) != len(rows) + 1:
    fail("G1", "原型总页数 %d != 05 表 %d + 1 元页" % (len(pages), len(rows)))

# G2 路由 1:1
route_owner = {}
for _id, pid, title, toks, _c in plan_pages:
    if len(toks) != 1:
        fail("G2", "%s %s 承载表内路由 %d 条（%s），应为恰好 1 条" % (pid, title, len(toks), toks or "无"))
    for t in toks:
        route_owner.setdefault(t, []).append(pid)
for name, route, _src in rows:
    owners = route_owner.get(route, [])
    if len(owners) != 1:
        fail("G2", "05 表路由 %s（%s）在原型出现 %d 次: %s" % (route, name, len(owners), owners))

# G3 页名对账（按路由定位原型页）
by_route = {}
for _id, pid, title, toks, _c in plan_pages:
    for t in toks:
        by_route[t] = (pid, title)
for name, route, _src in rows:
    if route not in by_route:
        continue  # 缺失已由 G2 报
    pid, title = by_route[route]
    expect = ALIAS.get(route, (name, name))
    if title not in expect:
        fail("G3", "%s(%s) data-title=%r 与 05 表页名 %r 不符（白名单: %s）" % (route, pid, title, name, expect[0]))

# G4 编号存在性（原型全文 + 05 表来源列 vs 01 卷定义）
req_ids = expand_ids(open(V01, encoding="utf-8").read())
refs = expand_ids(html)
for _n, _r, src in rows:
    refs |= expand_ids(src)
missing = sorted(i for i in refs if i not in req_ids)
if missing:
    fail("G4", "编号未在 01 卷定义: %s" % missing)

# G5 泳道计数
counts = {}
for route in table_routes:
    lane = route.split(".", 1)[0]
    counts[lane] = counts.get(lane, 0) + 1
for lane, want in sorted(LANES.items()):
    got = counts.get(lane, 0)
    if got != want:
        fail("G5", "泳道 %s 路由数 %d != 05 表尾注 %d" % (lane, got, want))

# ---------- G6 三向映射表覆盖（B3：用例-页-元素） ----------
# 新增门禁（文档体系重构 B3）：用例原型映射.md 必须全量承载 05 表 39 路由、
# SC-01~SC-14 全场景、且每页行元素列非空——防映射表与原型/页表脱钩。
MAP = os.path.join(DOCS, "原型设计", "界面原型", "用例原型映射.md")
if not os.path.exists(MAP):
    fail("G6", "映射表不存在: 原型设计/界面原型/用例原型映射.md")
else:
    mt = open(MAP, encoding="utf-8").read()
    m_routes, m_scs, m_empty_els, m_rows = set(), set(), [], 0
    section = None
    for line in mt.splitlines():
        if line.startswith("## 1."):
            section = "page"
            continue
        if line.startswith("## 2."):
            section = "scenario"
            continue
        if line.startswith("## "):
            section = None
            continue
        if not line.startswith("|") or section is None:
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 2 or set(cells[0]) <= set("- "):
            continue
        if section == "page":
            if cells[0].startswith("P"):
                m_rows += 1
                m_routes.add(cells[2])
                if len(cells) < 4 or not cells[3] or "无抽取元素" in cells[3]:
                    m_empty_els.append(cells[0])
                if cells[0] == "??":
                    fail("G6", "路由 %s 未落到原型页（页列为 ??）" % cells[2])
        elif section == "scenario":
            if cells[0].startswith("SC-"):
                m_scs.add(cells[0])
    miss_routes = sorted(route_set - m_routes)
    if miss_routes:
        fail("G6", "05 表路由未进映射表: %s" % miss_routes)
    want_sc = sorted("SC-%02d" % i for i in range(1, 15))
    miss_sc = sorted(set(want_sc) - m_scs)
    if miss_sc:
        fail("G6", "场景未进映射表: %s" % miss_sc)
    if m_rows != len(rows):
        fail("G6", "映射表页行 %d != 05 表 %d 行" % (m_rows, len(rows)))
    if m_empty_els:
        fail("G6", "元素列为空的页: %s" % m_empty_els)
    print("  G6 三向映射：页行 %d/路由 %d/场景 %d/元素空行 %d" % (m_rows, len(m_routes), len(m_scs), len(m_empty_els)))

# ---------- 输出 ----------
print("proto_contract_check: 原型 %d 页（含元页 %s） vs 05 1.4 %d 行 vs 01 卷编号 %d 个" % (
    len(pages), META_PID, len(rows), len(req_ids)))
print("  路由对账 %d 条 / 页名对账 %d 条（白名单别名 %d） / 编号引用 %d 个" % (
    len(table_routes), len(rows), len(ALIAS), len(refs)))
if fails:
    print("FAIL (%d):" % len(fails))
    for f in fails:
        print("  " + f)
    sys.exit(1)
print("PASS - 路由 1:1、页名白名单内、编号全部有定义、泳道计数 %s" % "/".join(
    "%s=%d" % (k, counts[k]) for k in ("shell", "media", "vision", "music", "book", "lobby")))
sys.exit(0)
