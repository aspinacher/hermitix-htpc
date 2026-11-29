# M7-a book.db DDL 独立双轨对单（主理人侧）：以 M7a-ddl-expected.json 为独立期望集，
# 对 0001_init.sql 建国库后 PRAGMA 内省，逐项 MATCH/FAIL。退出码非零=存在 FAIL。
import json
import re
import sqlite3
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXPECT = json.loads((ROOT / ".task-memory" / "M7a-ddl-expected.json").read_text(encoding="utf-8"))
SQL_PATH = ROOT / "hermitix-htpc/crates/hermitix-book/migrations/sqlite/0001_init.sql"
sql = SQL_PATH.read_text(encoding="utf-8")
flat = re.sub(r"\s+", "", sql)  # 去空白比对用

results = []


def check(item, ok, detail=""):
    results.append((item, bool(ok), detail))


def norm(s):
    return re.sub(r"\s+", "", s or "")


def check_bodies(table_sql):
    """提取建表 SQL 中全部 CHECK(...) 的括号配对内容。"""
    bodies = []
    for m in re.finditer(r"CHECK\s*\(", table_sql, re.IGNORECASE):
        i = m.end() - 1
        depth = 0
        for j in range(i, len(table_sql)):
            if table_sql[j] == "(":
                depth += 1
            elif table_sql[j] == ")":
                depth -= 1
                if depth == 0:
                    bodies.append(table_sql[i + 1:j])
                    break
    return bodies


conn = sqlite3.connect(":memory:")
conn.executescript(sql)
master = {
    r[0]: (r[1], r[2] or "")
    for r in conn.execute(
        "SELECT name, type, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'"
    )
}

# 对象名册：恰 8 对象（4 业务表 + 2 视图 + 2 公共件），索引另算
expected_objs = EXPECT["objects"]
actual_objs = {n: k for n, (k, _) in master.items() if k in ("table", "view")}
check("对象名册=8 且名称一致", set(actual_objs) == set(expected_objs),
      f"actual={sorted(actual_objs)}")

for name, spec in expected_objs.items():
    if name not in master:
        check(f"{name} 存在", False)
        continue
    kind, obj_sql = master[name]
    check(f"{name}.kind={spec['kind']}", kind == spec["kind"], f"actual={kind}")
    cols = list(conn.execute(f"PRAGMA table_info({name})"))
    col_names = [c[1] for c in cols]
    check(f"{name} 列恰为期望集（顺序一致）", col_names == spec["columns"],
          f"actual={col_names}")
    if spec["kind"] == "table":
        # PK
        pk_actual = sorted([(c[5], c[1]) for c in cols if c[5] > 0])
        pk_names = [n for _, n in pk_actual]
        pk_expect = spec["pk"].replace(" AUTOINCREMENT", "").split(", ")
        check(f"{name} PK={spec['pk']}", pk_names == pk_expect, f"actual={pk_names}")
        if "AUTOINCREMENT" in spec["pk"]:
            check(f"{name} AUTOINCREMENT", "AUTOINCREMENT" in obj_sql.upper())
        # NOT NULL / 可空口径
        for c in cols:
            if c[1] in ("created_at", "updated_at"):
                check(f"{name}.{c[1]} NOT NULL", c[3] == 1)
            if c[1] in ("deleted_at", "applied_at"):
                check(f"{name}.{c[1]} 可空", c[3] == 0)
        # CHECK 闭集
        bodies = [norm(b) for b in check_bodies(obj_sql)]
        for want in spec["checks"]:
            w = norm(want).replace("DEFAULT'queued'", "")
            check(f"{name} CHECK 含 [{want}]", any(w in b for b in bodies),
                  f"actual_checks={bodies}")
        # 索引：名称/列/部分索引 WHERE
        idx_actual = {
            r[1]: r for r in conn.execute(f"PRAGMA index_list({name})")
            if not r[1].startswith("sqlite_autoindex")
        }
        exp_idx = {i["name"]: i for i in spec["indexes"]}
        check(f"{name} 索引名集合一致", set(idx_actual) == set(exp_idx),
              f"actual={sorted(idx_actual)}")
        for iname, ispec in exp_idx.items():
            if iname not in master:
                continue
            isql = master[iname][1]
            inner = isql[isql.find("(") + 1:isql.rfind(")")]
            got = norm(inner).lower().replace("desc", " DESC").replace("  ", " ")
            want_cols = norm(ispec["cols"]).lower()
            # 列名+DESC 比对（统一大小写/空白）
            got_norm = re.sub(r"\s+", "", inner).lower()
            want_norm = re.sub(r"\s+", "", ispec["cols"]).lower()
            check(f"索引 {iname} 列={ispec['cols']}", got_norm == want_norm,
                  f"actual={inner.strip()}")
            if "where" in ispec:
                check(f"索引 {iname} WHERE {ispec['where']}",
                      norm(ispec["where"]).lower() in norm(isql).lower())
            else:
                check(f"索引 {iname} 无 WHERE", "where" not in isql.lower())
            check(f"索引 {iname} 非唯一", idx_actual[iname][2] == 0)
        if spec["kind"] == "table":
            check(f"{name} 无唯一索引/约束",
                  all(r[2] == 0 for r in idx_actual.values())
                  and "UNIQUE" not in obj_sql.upper())
    else:
        # 视图列数已由列比对覆盖
        pass

# items 视图 domain 字面 'book'
if "items" in master:
    check("items 视图 domain 字面 'book'", "'book'" in master["items"][1])
if "v_books_by_author" in master:
    check("v_books_by_author 恰三列", len(EXPECT["objects"]["v_books_by_author"]["columns"]) == 3)
# sync_outbox entity_type 无白名单 CHECK
if "sync_outbox" in master:
    so_sql = master["sync_outbox"][1]
    check("sync_outbox entity_type 无白名单 CHECK",
          not re.search(r"CHECK\s*\([^)]*entity_type", so_sql, re.IGNORECASE))

# 红线
first_line = sql.splitlines()[0] if sql.splitlines() else ""
check("首行注释保留文档流水号 0009", "0009" in first_line, first_line)
check("TXT_NOW 零残留", "TXT_NOW" not in sql)
check("禁 reading_progress（表与列零出现）", not re.search(r"\breading_progress\b", sql))
check("禁 authors 独立表", not re.search(r"CREATE\s+TABLE\s+(IF\s+NOT\s+EXISTS\s+)?authors\b", sql, re.IGNORECASE))
check("全库无 UNIQUE 字样（无第二唯一约束）", "UNIQUE" not in sql.upper())
for forbidden in ["series", "isbn", "publisher", "published_year", "page_count",
                  "cover_key", "genres", "tags"]:
    check(f"参考稿列 {forbidden} 零出现", not re.search(rf"\b{forbidden}\b", sql))

fails = [r for r in results if not r[1]]
for item, ok, detail in results:
    print(f"{'MATCH' if ok else 'FAIL'}  {item}" + (f"  | {detail}" if not ok and detail else ""))
print(f"\n合计 {len(results)} 项：MATCH {len(results) - len(fails)} / FAIL {len(fails)}")
sys.exit(1 if fails else 0)
