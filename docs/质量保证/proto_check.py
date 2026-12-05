# -*- coding: utf-8 -*-
"""B3 机校 v2：标签配平 / tabs 容器（HTMLParser 偏移法）/ goto / 重复 id / pid 连续 / 类名 / 图标 / 占位"""
import re, sys
from html.parser import HTMLParser

BASE = "D:/workspace/hermitix-htpc/docs/原型设计/界面原型/交互原型/"
html = open(BASE + "index.html", encoding="utf-8").read()
fails = []
LINE_OFF = [0]
for ln in html.split("\n"):
    LINE_OFF.append(LINE_OFF[-1] + len(ln) + 1)
def abspos(line, col): return LINE_OFF[line - 1] + col

# ---- 1. 标签配平 ----
VOID = {"area","base","br","col","embed","hr","img","input","link","meta","param","source","track","wbr"}
class Bal(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack, self.errs = [], []
    def handle_starttag(self, tag, attrs):
        if tag not in VOID: self.stack.append((tag, self.getpos()))
    def handle_endtag(self, tag):
        if tag in VOID: return
        if not self.stack: self.errs.append("extra </%s>" % tag); return
        if self.stack[-1][0] == tag: self.stack.pop()
        else:
            for i in range(len(self.stack)-1, -1, -1):
                if self.stack[i][0] == tag:
                    for t, p in self.stack[i+1:]: self.errs.append("unclosed <%s> @%s" % (t, p))
                    del self.stack[i:]; return
            self.errs.append("mismatch </%s>" % tag)
b = Bal(); b.feed(html)
if b.errs or b.stack: fails.append("TAGS errs=%s stack=%s" % (b.errs[:3], b.stack[:3]))
print("tags:", "OK" if not b.errs and not b.stack else "FAIL", "| errs=%d stack=%d" % (len(b.errs), len(b.stack)))

# ---- 2. tabs 容器配对（偏移法） ----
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
ts = TabsScan(); ts.feed(html)
n_containers = html.count("<div data-tabs>")
print("tabs containers:", n_containers, "| matched spans:", len(ts.spans))
if len(ts.spans) != n_containers:
    fails.append("TABS: container count %d != matched %d" % (n_containers, len(ts.spans)))
else:
    for st, en in ts.spans:
        body = html[st:en]
        has_tabs = 'class="tabs"' in body
        has_panels = 'class="tab-panels"' in body
        if not (has_tabs and has_panels):
            fails.append("TABS: container @off %d tabs=%s panels=%s" % (st, has_tabs, has_panels))
    print("tabs pairing:", "OK (all %d containers have .tabs + .tab-panels)" % n_containers if not any("TABS" in f for f in fails) else "FAIL")

# ---- 3. data-goto 目标 ----
ids = set(re.findall(r'\bid="(p\d+|cover)"', html))
gotos = set(re.findall(r'data-goto="([^"]+)"', html))
missing = gotos - ids
if missing: fails.append("GOTO missing: %s" % sorted(missing))
print("goto:", "OK (%d targets)" % len(gotos) if not missing else "FAIL %s" % sorted(missing))

# ---- 4. 重复 id ----
all_ids = re.findall(r'\bid="([^"]+)"', html)
dups = sorted({x for x in all_ids if all_ids.count(x) > 1})
if dups: fails.append("DUP ids: %s" % dups)
print("dup ids:", "OK" if not dups else "FAIL %s" % dups)

# ---- 5. pid 连续 ----
nums = sorted(int(p[1:]) for p in re.findall(r'data-pid="(P\d+)"', html))
if nums != list(range(len(nums))): fails.append("PIDS not continuous from 0: %s" % nums)
print("pids: 0..%d (%d pages)" % (nums[-1] if nums else -1, len(nums)))

# ---- 6. 类名覆盖（JS 钩子类白名单） ----
JS_HOOKS = {"cd-h", "cd-m", "cd-s", "stage-page", "is-on", "is-active", "is-open", "sidebar", "app", "main"}
css = open(BASE + "hifi.css", encoding="utf-8").read()
css_classes = set(re.findall(r'\.([a-zA-Z][\w-]*)', css))
used = set()
for m in re.findall(r'class="([^"]+)"', html):
    used.update(m.split())
undef = sorted(c for c in used if c not in css_classes and c not in JS_HOOKS and not c.startswith("hermitix"))
if undef: fails.append("UNDEF classes: %s" % undef)
print("undef classes:", "OK" if not undef else "FAIL %s" % undef)

# ---- 7. 图标合法 ----
js = open(BASE + "hifi.js", encoding="utf-8").read()
m = re.search(r'var ICONS\s*=\s*\{(.*?)\};', js, re.S)
icons = set(re.findall(r'"?([\w-]+)"?\s*:', m.group(1))) if m else set()
used_icons = set(re.findall(r'data-icon="([\w-]+)"', html))
bad_icons = sorted(used_icons - icons)
if bad_icons: fails.append("BAD icons: %s" % bad_icons)
print("icons:", "OK (%d used)" % len(used_icons) if not bad_icons else "FAIL %s" % bad_icons)

# ---- 8. 占位符 ----
ph = [kw for kw in ("TODO", "FIXME", "Lorem", "lorem", "XXX") if kw in html]
if ph: fails.append("PLACEHOLDER: %s" % ph)
print("placeholders:", "OK" if not ph else "FAIL %s" % ph)

print()
if fails:
    print("=== FAIL ==="); [print(" -", f) for f in fails]; sys.exit(1)
print("=== ALL CHECKS PASS ===")