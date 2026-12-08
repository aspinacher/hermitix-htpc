# -*- coding: utf-8 -*-
"""check_docs.py - 方案文档机器一致性校验（质量门禁 P1）
规则: R-ref R-id R-count R-term R-struct R-pri R-dir
用法: python docs/质量保证/check_docs.py
退出码: 0=全绿 1=违规；报告写入同目录 机器校验.json
"""
import json, os, sys
from pathlib import Path

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"
# 旧版本文档归档目录（2026-11-26 用户裁决：v2 交付之前的旧文献整体移入备份目录）。
# 门禁目标（功能点卡库/结构必达/术语必达）仍照常巡检归档件，计数与口径不变；
# R-ref 扫描范围保持 docs/ 在役文档。
ARCHIVE = ROOT / "备份" / "旧文档-20261126"
FP = ARCHIVE / "架构设计" / "功能规格"

DOMAINS = [
    ("通用基础", "COM"),
    ("视频领域", "MED"),
    ("图片领域", "VIS"),
    ("音乐领域", "MUS"),
    ("书籍领域", "BOO"),
    ("游戏领域", "LOB"),
]

TERM_REQ = {
    "hermitix-htpc": [
        "备份/旧文档-20261126/方案总览/融合方案.md",
        "备份/旧文档-20261126/任务规划/执行计划.md",
    ],
    "hermitix-htpc-server": ["备份/旧文档-20261126/方案总览/融合方案.md"],
    "GpuExclusiveGuard": [
        "备份/旧文档-20261126/架构设计/架构设计.md",
        "备份/旧文档-20261126/架构设计/业务流程.md",
    ],
    "AudioExclusiveGuard": ["备份/旧文档-20261126/架构设计/架构设计.md"],
    "FullscreenGuard": [
        "备份/旧文档-20261126/架构设计/架构设计.md",
        "备份/旧文档-20261126/架构设计/功能规格/功能共存.md",
    ],
    "DomainLifecycle": [
        "备份/旧文档-20261126/架构设计/架构设计.md",
        "备份/旧文档-20261126/接入指南/新域接入.md",
    ],
    "[vision.slideshow]": ["备份/旧文档-20261126/架构设计/架构设计.md"],
    "captions": ["备份/旧文档-20261126/架构设计/接口契约.md"],
    "COM-11": [
        "备份/旧文档-20261126/架构设计/功能规格/功能点索引.md",
        "备份/旧文档-20261126/架构设计/功能规格/功能协作.md",
    ],
    "COM-12": ["备份/旧文档-20261126/架构设计/功能规格/功能点索引.md"],
    "hermitix-muse": [
        "备份/旧文档-20261126/方案总览/融合方案.md",
        "备份/旧文档-20261126/任务规划/迁移任务清单.md",
    ],
}

STRUCT_REQ = {
    "备份/旧文档-20261126/架构设计/架构设计.md": [
        "整体分层", "Guard", "启动", "Profile", "配置", "错误", "性能", "测试", "扩展点",
    ],
    "备份/旧文档-20261126/架构设计/业务流程.md": [
        "全局约定", "认证与会话", "媒体播放", "跨域交易", "错误码", "核对清单",
    ],
    "备份/旧文档-20261126/架构设计/接口契约.md": [
        "通信协议", "端点", "预签名", "限流", "安全",
    ],
    "备份/旧文档-20261126/架构设计/代码结构.md": [
        "Workspace", "代码地图", "运行时对象", "调用链", "通信机制", "编码规范",
    ],
    "备份/旧文档-20261126/架构设计/界面交互.md": [
        "布局", "交互规格", "键盘导航", "状态", "动画", "空状态",
    ],
    "docs/质量保证/质量门禁.md": [
        "质量属性", "六道门", "问题分级", "冻结",
    ],
}

# ---------- 文档体系重构 B2 增补（08 §6 门禁扩列） ----------
# R-srs：01 需求卷必须具备 GB/T 9385 SRS 规格头要素关键词（国标册件准入）。
SRS_REQ = {
    "docs/需求文档/需求功能/01-需求与功能点详设.md": [
        "SRS 规格头", "范围", "引用文件", "术语与缩略语", "总体描述", "功能需求",
        "性能需求", "接口需求", "数据需求", "软件属性", "验收环境", "需求追溯矩阵",
    ],
}
# R-ddd：各域说明必须具备 DDD 战略层三件关键词（限界上下文/上下文映射/通用语言）。
DDD_REQ = [
    "docs/需求文档/领域细分/通用基础/说明.md",
    "docs/需求文档/领域细分/视频领域/说明.md",
    "docs/需求文档/领域细分/图片领域/说明.md",
    "docs/需求文档/领域细分/音乐领域/说明.md",
    "docs/需求文档/领域细分/书籍领域/说明.md",
    "docs/需求文档/领域细分/游戏领域/说明.md",
    "docs/需求文档/领域细分/办公领域/说明.md",
    "docs/需求文档/领域细分/学习领域/说明.md",
    "docs/需求文档/领域细分/文件管理/说明.md",
]
DDD_KEYWORDS = ["限界上下文", "上下文映射", "通用语言"]

# 规划中尚不存在的产物（任务卡产出物），R-ref 白名单
PLANNED = {"/README.md", "README.md", "docs/发布流程/检查清单.md",
           ".task-memory/phaseN/ops-weekly.md", ".task-memory/phase3/acceptance/defects.md",
           "研发流程/README.md", "研发流程/评审模板/阶段门评审.md"}

issues = []

def add(rule, where, msg):
    issues.append({"rule": rule, "where": str(where), "msg": msg})

def all_md():
    out = []
    for dp, dirs, fns in os.walk(DOCS):
        dirs[:] = [d for d in dirs if d != "node_modules"]
        for fn in fns:
            if fn.endswith(".md"):
                out.append(Path(dp) / fn)
    return out

MD_FILES = all_md()

# ---------- R-ref ----------
SPLIT_CHARS = "()[]<>" + chr(96) + chr(34) + chr(39) + "，、；：!?！？|*《》（）【】。" + "\u3002\uFF0E\u2026\u2014\u3000"
for f in MD_FILES:
    text = f.read_text(encoding="utf-8", errors="ignore")
    for ch in SPLIT_CHARS:
        text = text.replace(ch, " ")
    for tok in text.split():
        if ".md" not in tok or "/" not in tok:
            continue
        tok_n = tok
        if tok_n.count(".md") != 1:
            continue
        cand = (f.parent / tok_n).resolve()
        if cand.exists():
            continue
        if (DOCS / tok_n).resolve().exists():
            continue
        if (ROOT / tok_n).resolve().exists():
            continue
        if tok_n in PLANNED or tok_n.lstrip("/") in PLANNED:
            continue
        add("R-ref", str(f.relative_to(DOCS)), "引用目标不存在: " + tok_n)

# ---------- 功能点编号/计数 ----------
def md_id(fname):
    base = fname[:-3] if fname.endswith(".md") else fname
    parts = base.split("-")
    if len(parts) >= 2:
        return parts[0] + "-" + parts[1]
    return base

index_text = (FP / "功能点索引.md").read_text(encoding="utf-8", errors="ignore")
all_ids = []
domain_counts = {}

for dname, code in DOMAINS:
    ddir = FP / dname
    详情 = ddir / "详情说明"
    files = sorted(x for x in 详情.glob("*.md") if x.is_file())
    fids = [md_id(x.name) for x in files]
    for x in files:
        if md_id(x.name) == x.name[:-3]:
            add("R-id", x.name, "详情卡文件名不符合 编号-名称.md 规范")
    ov = (ddir / "功能一览.md").read_text(encoding="utf-8", errors="ignore")
    oids = set()
    for line in ov.splitlines():
        s = line.strip()
        if s.startswith("| " + code + "-"):
            first = s[2:].split("|")[0].strip()
            oids.add(first)
    idx_n = -1
    marker = code + "（"
    pos = index_text.find(marker)
    if pos != -1:
        seg = index_text[pos:pos + 30]
        try:
            idx_n = int(seg.split("（")[1].split("）")[0])
        except Exception:
            idx_n = -1
    if not (len(files) == len(oids) == idx_n):
        add("R-count", dname, "详情=" + str(len(files)) + " 一览=" + str(len(oids)) + " 索引=" + str(idx_n) + " 不一致")
    if oids != set(fids):
        only_o = sorted(oids - set(fids))
        only_f = sorted(set(fids) - oids)
        add("R-id", dname, "一览/详情不一致 仅一览:" + str(only_o) + " 仅详情:" + str(only_f))
    index_ids_domain = set()
    for line in index_text.splitlines():
        s = line.strip()
        if s.startswith("| " + code + "-"):
            first = s[2:].split("|")[0].strip()
            index_ids_domain.add(first)
    miss_详情 = sorted(index_ids_domain - set(fids))
    miss_index = sorted(set(fids) - index_ids_domain)
    if miss_详情:
        add("R-id", dname, "索引有但无详情卡: " + str(miss_详情))
    if miss_index:
        add("R-id", dname, "详情卡未入索引: " + str(miss_index))
    for x in files:
        t = x.read_text(encoding="utf-8", errors="ignore")
        pri = None
        for line in t.splitlines():
            if line.strip().startswith("| 优先级 |"):
                pri = line.split("|")[2].strip()
                break
        if pri is not None and pri not in ("P0", "P1", "P2"):
            add("R-pri", x.name, "非法优先级: " + str(pri))
    all_ids += fids
    domain_counts[dname] = len(files)

dup = sorted(set(i for i in all_ids if all_ids.count(i) > 1))
if dup:
    add("R-id", "全局", "重复编号: " + str(dup))

# ---------- R-term ----------
for term in TERM_REQ:
    for d in TERM_REQ[term]:
        fp = ROOT / d
        if not fp.exists():
            add("R-term", d, "必达文档不存在（术语 " + term + "）")
            continue
        if term not in fp.read_text(encoding="utf-8", errors="ignore"):
            add("R-term", d, "缺少术语: " + term)

# ---------- R-struct ----------
for doc in STRUCT_REQ:
    fp = ROOT / doc
    if not fp.exists():
        add("R-struct", doc, "文档不存在")
        continue
    t = fp.read_text(encoding="utf-8", errors="ignore")
    for s in STRUCT_REQ[doc]:
        if s not in t:
            add("R-struct", doc, "缺章节关键词: " + s)

# ---------- R-dir ----------
# 用户硬规则（2026-11-25）：docs/ 全树目录名一律四字中文；英文强制项均在 docs/ 外
# （crates/app/xtask/.github/.cargo/.task-memory/phaseN 与服务端仓），docs/ 内零例外。
DIR_WHITELIST = {"phaseN", "phase3-acceptance", "研发流程"}
for _dp, _dirs, _files in os.walk(DOCS):
    for _d in _dirs:
        _rel = str((Path(_dp) / _d).relative_to(DOCS)).replace(os.sep, "/")
        if _rel in DIR_WHITELIST or any(seg in DIR_WHITELIST for seg in _rel.split("/")):
            continue
        if not (len(_d) == 4 and all("\u4e00" <= c <= "\u9fff" for c in _d)):
            add("R-dir", _rel, "目录名非四字中文（用户 2026-11-25 硬规则）: " + _d)

# ---------- R-srs ----------
for _doc, _keys in SRS_REQ.items():
    _fp = ROOT / _doc
    if not _fp.exists():
        add("R-srs", _doc, "文档不存在")
        continue
    _txt = _fp.read_text(encoding="utf-8", errors="ignore")
    for _k in _keys:
        if _k not in _txt:
            add("R-srs", _doc, "缺 SRS 要素关键词: " + _k)

# ---------- R-ddd ----------
for _doc in DDD_REQ:
    _fp = ROOT / _doc
    if not _fp.exists():
        add("R-ddd", _doc, "域说明不存在（DDD 战略层载体）")
        continue
    _txt = _fp.read_text(encoding="utf-8", errors="ignore")
    for _k in DDD_KEYWORDS:
        if _k not in _txt:
            add("R-ddd", _doc, "缺 DDD 战略层关键词: " + _k)

report = {
    "total_docs": len(MD_FILES),
    "feature_cards": len(all_ids),
    "domain_counts": domain_counts,
    "issues": issues,
    "verdict": "PASS" if not issues else "FAIL",
}
out = Path(__file__).parent / "审计报告" / "机器校验.json"
out.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8", newline="\n")


# ---------- 追加型族告警线机检（rule-22⑪：提醒会遗忘，保障不会） ----------
# 阶段总结*.md 为追加型：12,000B 告警（WARN 列出，提示拆册）；15,000B 硬超限计入 issues（FAIL）。
print("--- 追加型族监控（阶段总结*.md）---")
append_dir = Path(__file__).parent.parent / "交付成果"
append_files = sorted(append_dir.glob("阶段总结*.md")) if append_dir.is_dir() else []
for af in append_files:
    b = af.stat().st_size
    flag = "OK" if b <= 12000 else ("WARN" if b <= 15000 else "OVER")
    print("  [" + flag + "] " + af.name + " " + str(b) + "B")
    if b > 15000:
        issues.append({"rule": "R22-append", "where": af.name, "msg": "追加型硬超限 " + str(b) + "B > 15000B，按只写最新册拆分"})
if not append_files:
    issues.append({"rule": "R22-append", "where": "交付成果", "msg": "追加型族扫描为空（目录漂移？）"})
print("扫描文档: " + str(len(MD_FILES)) + "  功能点卡: " + str(len(all_ids)))
print("结论: " + report["verdict"] + "  违规: " + str(len(issues)))
for i in issues:
    print("  [" + i["rule"] + "] " + i["where"] + ": " + i["msg"])
sys.exit(0 if not issues else 1)
