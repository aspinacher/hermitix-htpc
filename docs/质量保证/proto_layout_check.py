# -*- coding: utf-8 -*-
"""原型布局与设计规范机校 v3：col 越级 / 硬编码色 / tab-panel 键配对 / 浮层落点 / 表单与数字属性 / 图表无障碍 / 标题一致性 / 空按钮"""
import re, sys
from html.parser import HTMLParser

BASE = "D:/workspace/hermitix-htpc/docs/原型设计/界面原型/交互原型/"
html = open(BASE + "index.html", encoding="utf-8").read()
fails, warns, infos = [], [], []

VOID = {"area","base","br","col","embed","hr","img","input","link","meta","param","source","track","wbr"}
LINE_OFF = [0]
for ln in html.split("\n"):
    LINE_OFF.append(LINE_OFF[-1] + len(ln) + 1)
def abspos(line, col): return LINE_OFF[line - 1] + col

# ---- 1. col-* 必须有 .grid 祖先 ----
class GridScan(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack, self.bad = [], []
    def handle_starttag(self, tag, attrs):
        d = dict(attrs)
        if tag not in VOID:
            self.stack.append({"tag": tag, "cls": d.get("class", ""), "start": abspos(*self.getpos())})
    def handle_endtag(self, tag):
        if tag in VOID: return
        if self.stack and self.stack[-1]["tag"] == tag:
            self.stack.pop()
    def handle_data(self, data): pass
# 收集每个元素的 class + 祖先链
class TreeScan(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack, self.els = [], []
    def handle_starttag(self, tag, attrs):
        d = dict(attrs)
        if tag in VOID:
            self.els.append({"tag": tag, "cls": d.get("class", ""), "parents": [e["cls"] for e in self.stack], "pos": self.getpos()})
            return
        self.els.append({"tag": tag, "cls": d.get("class", ""), "parents": [e["cls"] for e in self.stack], "pos": self.getpos()})
        self.stack.append({"tag": tag, "cls": d.get("class", "")})
    def handle_endtag(self, tag):
        if tag in VOID: return
        if self.stack and self.stack[-1]["tag"] == tag:
            self.stack.pop()
ts = TreeScan(); ts.feed(html)
COL_RE = re.compile(r'\bcol-(\d+)\b')
for el in ts.els:
    m = COL_RE.search(el["cls"] or "")
    if not m: continue
    n = int(m.group(1))
    if n not in (3, 4, 6, 8, 9, 12):
        fails.append("COL-SPAN @%s: col-%d 未定义 (css 仅 3/4/6/8/9/12)" % (el["pos"], n))
    if not any("grid" in p.split() for p in el["parents"]):
        fails.append("COL-ORPHAN @%s: %s 无 .grid 父级" % (el["pos"], el["cls"]))
print("col-* elements:", sum(1 for el in ts.els if COL_RE.search(el["cls"] or "")))

# ---- 2. 内联硬编码色值（禁非 var() 颜色） ----
COLOR_LIT = re.compile(r'(?:color|background|background-color|border-color|fill|stroke)\s*:\s*(#[0-9a-fA-F]{3,8}\b|rgba?\([^)]*\))')
for i, ln in enumerate(html.split("\n"), 1):
    for st in re.findall(r'style="([^"]*)"', ln):
        for m in COLOR_LIT.finditer(st):
            warns.append("COLOR-LITERAL @%d: %s" % (i, m.group(0)))

# ---- 3. tabs 容器内 tab/panel 键配对 + 唯一 is-on ----
class TabsScan(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack, self.spans = [], []
    def handle_starttag(self, tag, attrs):
        d = dict(attrs)
        if tag not in VOID:
            self.stack.append({"tag": tag, "tabs": "data-tabs" in d, "start": abspos(*self.getpos())})
    def handle_endtag(self, tag):
        if tag in VOID: return
        if self.stack and self.stack[-1]["tag"] == tag:
            top = self.stack.pop()
            if top["tabs"]:
                self.spans.append((top["start"], abspos(*self.getpos())))
ts2 = TabsScan(); ts2.feed(html)
n_tabs = 0
for st, en in ts2.spans:
    body = html[st:en]
    tabs = re.findall(r'data-tab="([^"]+)"', body)
    panels = re.findall(r'data-panel="([^"]+)"', body)
    n_tabs += len(tabs)
    if set(tabs) != set(panels):
        fails.append("TAB-KEYS @off%d: tabs=%s panels=%s" % (st, tabs, panels))
    if len(tabs) != len(panels):
        fails.append("TAB-COUNT @off%d: %d tabs vs %d panels" % (st, len(tabs), len(panels)))
    if body.count('class="tab is-on"') != 1:
        fails.append("TAB-ACTIVE @off%d: is-on tabs = %d" % (st, body.count('class="tab is-on"')))
    if body.count('tab-panel is-on') != 1:
        fails.append("PANEL-ACTIVE @off%d: is-on panels = %d" % (st, body.count('tab-panel is-on')))
print("tabs containers:", len(ts2.spans), "| tab buttons:", n_tabs)

# ---- 4. 浮层触发落点存在 ----
for attr in ("data-modal-open", "data-drawer-open", "data-sheet-open", "data-menu-open"):
    for m in re.findall(attr + r'="([^"]+)"', html):
        tgt = m.lstrip("#")
        if ('id="%s"' % tgt) not in html:
            fails.append("OVERLAY-TARGET: %s=%s 无对应 id" % (attr, m))

# ---- 5. 表单属性与数字属性 ----
for m in re.finditer(r'<form[^>]*data-validate[^>]*>', html):
    pass
for m in re.finditer(r'data-min="([^"]*)"', html):
    if not m.group(1).isdigit():
        fails.append("FORM-MIN non-numeric: %s" % m.group(1))
for attr in ("data-count-to", "data-progress", "data-loading"):
    for m in re.finditer(attr + r'="([^"]*)"', html):
        if not m.group(1).isdigit():
            fails.append("NUMERIC-ATTR %s=%s 非纯数字" % (attr, m.group(1)))

# ---- 6. 图表无障碍（role=img + aria-label） ----
for m in re.finditer(r'<div class="chart-bars">', html):
    i = m.start()
    seg = html[i:i+3000]
    if 'role="img"' not in seg.split("</div>\n                  </div>")[0]:
        warns.append("CHART-A11Y @off%d: .chart-bars 缺 role=img/aria-label（05 §图表要求 role=img+数据表兜底）" % i)

# ---- 7. 标题一致性：h1 == data-title == topbar-title ----
for m in re.finditer(r'<section class="page" id="(p\d+)" data-pid="[^"]*" data-title="([^"]+)">(.*?)</section>', html, re.S):
    pid, title, body = m.group(1), m.group(2), m.group(3)
    h1 = re.search(r'<h1 class="(h1|h2)">([^<]+)</h1>', body)
    tb = re.search(r'<span class="topbar-title">([^<]+)</span>', body)
    if not h1:
        fails.append("TITLE-H1 %s: none vs %r" % (pid, title))
    elif h1.group(1) == "h2":
        infos.append("TITLE-H1-CONTENTFIRST %s: %r (h2 内容优先标题，05 允许) vs data-title %r" % (pid, h1.group(2), title))
    elif h1.group(2) != title:
        fails.append("TITLE-H1 %s: %r vs %r" % (pid, h1.group(2), title))
    if not tb or tb.group(1) != title:
        fails.append("TITLE-TOPBAR %s: %r vs %r" % (pid, tb.group(1) if tb else None, title))

# ---- 8. 空按钮（无 data-icon 且无文本） ----
for i, m in enumerate(re.finditer(r'<button[^>]*>(.*?)</button>', html, re.S)):
    inner = re.sub(r'<[^>]+>', '', m.group(1)).strip()
    if not inner and 'data-icon' not in m.group(0):
        fails.append("EMPTY-BUTTON @%d" % html[:m.start()].count("\n"))

print()
if infos:
    print("=== INFO (%d) ===" % len(infos))
    for w in infos[:40]: print(" -", w)
if warns:
    print("=== WARN (%d) ===" % len(warns))
    for w in warns[:40]: print(" -", w)
if fails:
    print("=== FAIL (%d) ===" % len(fails))
    for f in fails[:40]: print(" -", f)
    sys.exit(1)
print("=== LAYOUT CHECK PASS (warnings=%d) ===" % len(warns))