#!/usr/bin/env python3
"""M6-a #153 DDL 对单核验：主理人独立期望集 vs 工人自建 0001_init.sql。
独立双轨：不信任工人自建机校，直接用 sqlite3 实建国库 + PRAGMA 内省比对
.task-memory/M6a-ddl-expected.json（期望源=03 卷 §4.3 原文）。
"""
import json
import re
import sqlite3
import sys

EXP = json.load(open(r"D:\workspace\hermitix-htpc\.task-memory\M6a-ddl-expected.json", encoding="utf-8"))
SQL = open(r"D:\workspace\hermitix-htpc\hermitix-htpc\crates\hermitix-music\migrations\sqlite\0001_init.sql", encoding="utf-8").read()

fails, warns, infos = [], [], []


def fail(msg):
    fails.append(msg)


# ---- 1. 实建国库（sqlite3 独立执行 DDL，另证可执行性）----
con = sqlite3.connect(":memory:")
try:
    con.executescript(SQL)
except Exception as e:
    fail(f"DDL 执行失败：{e}")
    print("\n".join(fails))
    sys.exit(1)

master = con.execute("SELECT name, type FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%'").fetchall()
names_type = {n: t for n, t in master}

# ---- 2. 对象集合 ----
exp_objs = set(EXP["objects"])
act_objs = set(names_type)
if exp_objs - act_objs:
    fail(f"缺失对象：{sorted(exp_objs - act_objs)}")
if act_objs - exp_objs:
    fail(f"多余对象：{sorted(act_objs - exp_objs)}")
tables = sorted(n for n, t in names_type.items() if t == "table")
views = sorted(n for n, t in names_type.items() if t == "view")
exp_tables = sorted(n for n, o in EXP["objects"].items() if o["kind"] == "table")
exp_views = sorted(n for n, o in EXP["objects"].items() if o["kind"] == "view")
if tables != exp_tables:
    fail(f"表集合不符：缺 {sorted(set(exp_tables)-set(tables))} 多 {sorted(set(tables)-set(exp_tables))}")
if views != exp_views:
    fail(f"视图集合不符：缺 {sorted(set(exp_views)-set(views))} 多 {sorted(set(views)-set(exp_views))}")
if len(tables) != 11 or len(views) != 1:
    fail(f"对象计数不为 11 表（9 域表+2 公共件表）+1 视图：实际 {len(tables)} 表 + {len(views)} 视图")
else:
    infos.append(f"对象集合 MATCH：{len(tables)} 表（9 域表 + sync_outbox/schema_version 两公共件表）+ {len(views)} 视图 = 12 对象")

# ---- 3. 每表列集合（PRAGMA table_info 内省）----
for oname, o in EXP["objects"].items():
    if oname not in names_type:
        continue
    if o["kind"] == "view":
        cols = [r[1] for r in con.execute(f"PRAGMA table_info({oname})")]
    else:
        cols = [r[1] for r in con.execute(f"PRAGMA table_info({oname})")]
    exp_cols = o["columns"]
    if cols != exp_cols:
        if set(cols) == set(exp_cols) and sorted(cols) == sorted(exp_cols):
            warns.append(f"{oname} 列顺序不同（集合一致）：{cols} vs {exp_cols}")
        else:
            fail(f"{oname} 列集合不符：缺 {sorted(set(exp_cols)-set(cols))} 多 {sorted(set(cols)-set(exp_cols))}")
    else:
        infos.append(f"{oname} 列集合 MATCH（{len(cols)} 列，顺序一致）")

# ---- 4. 索引：集合+列+唯一性+WHERE ----
for oname, o in EXP["objects"].items():
    if o["kind"] != "table":
        continue
    exp_idx = {i["name"]: i for i in o.get("indexes", [])}
    act_idx = {}
    for il in con.execute(f"PRAGMA index_list({oname})"):
        # il: seq, name, unique, origin, partial；origin='pk' 的 sqlite_autoindex_* 是 PK 隐式索引，非期望集比对面
        iname, unique, origin, partial = il[1], il[2], il[3], il[4]
        if origin == "pk":
            continue
        cols = [r[2] for r in con.execute(f"PRAGMA index_info({iname})")]
        sql_row = con.execute("SELECT sql FROM sqlite_master WHERE name=?", (iname,)).fetchone()
        isql = sql_row[0] if sql_row and sql_row[0] else ""
        where_m = re.search(r"WHERE\s+(.+?)\s*$", isql, re.I | re.S)
        act_idx[iname] = {"cols": ", ".join(cols), "unique": bool(unique), "where": where_m.group(1).strip() if where_m else None}
    exp_names, act_names = set(exp_idx), set(act_idx)
    if exp_names - act_names:
        fail(f"{oname} 缺索引：{sorted(exp_names - act_names)}")
    if act_names - exp_names:
        fail(f"{oname} 多索引：{sorted(act_names - exp_names)}")
    for n in exp_names & act_names:
        e, a = exp_idx[n], act_idx[n]
        if a["cols"].replace("DESC", "DESC").strip() != e["cols"].strip():
            if a["cols"].replace(" DESC", "").replace("DESC", "").strip() != e["cols"].replace(" DESC", "").strip():
                fail(f"{oname}.{n} 索引列不符：{a['cols']} vs 期望 {e['cols']}")
            else:
                infos.append(f"{oname}.{n} 列 MATCH（DESC 修饰：{a['cols']}）")
        else:
            infos.append(f"{oname}.{n} 列 MATCH（{a['cols']}）")
        if e.get("unique") and not a["unique"]:
            fail(f"{oname}.{n} 应为唯一索引")
        ew = e.get("where")
        if ew:
            if not a["where"]:
                fail(f"{oname}.{n} 缺 WHERE 谓词（期望 {ew}）")
            elif ew.replace(" ", "") not in a["where"].replace(" ", ""):
                fail(f"{oname}.{n} WHERE 不符：{a['where']} vs 期望 {ew}")
            else:
                infos.append(f"{oname}.{n} WHERE MATCH（{a['where']}）")
    # 唯一索引红线：playlist_tracks unique_indexes_must_be == 0
    if o.get("unique_indexes_must_be") == 0:
        uniq = [n for n, a in act_idx.items() if a["unique"]]
        if uniq:
            fail(f"【红线1】{oname} 禁唯一索引但存在：{uniq}")
        else:
            infos.append(f"【红线1】{oname} 零唯一索引 MATCH")

# ---- 5. CHECK 谓词 ----
for oname, o in EXP["objects"].items():
    if o["kind"] != "table":
        continue
    ddl = con.execute("SELECT sql FROM sqlite_master WHERE name=? AND type='table'", (oname,)).fetchone()[0] or ""
    for c in o.get("checks", []):
        ok = all(re.sub(r"\s+", " ", frag) in re.sub(r"\s+", " ", ddl) for frag in c["expr_contains"])
        if not ok:
            fail(f"{oname} 缺 CHECK 谓词 {c['expr_contains']}")
        else:
            infos.append(f"{oname} CHECK MATCH：{c['expr_contains']}")

# ---- 6. items 视图细节 ----
if "items" in views:
    vsql = con.execute("SELECT sql FROM sqlite_master WHERE name='items' AND type='view'").fetchone()[0] or ""
    if "'music'" not in vsql:
        fail("items 视图 domain 字面量缺 'music'")
    else:
        infos.append("items 视图 domain='music' MATCH")
    if "cover_thumb_id" not in vsql:
        fail("items 视图缺 cover_thumb_id")
    if "cover_key" not in vsql:
        fail("items 视图 cover_thumb_id 未映射 cover_key")
    else:
        infos.append("items 视图 cover_thumb_id←cover_key MATCH")
    if "music_track_cache" not in vsql:
        fail("items 视图源非 music_track_cache")

# ---- 7. 红线 R1/R2/R5/R6（DDL 文本级）----
low = SQL.lower()
# R1 全文件 UNIQUE 零出现
uniq_hits = low.count("unique")
if uniq_hits:
    fail(f"【红线1】DDL 全文件 UNIQUE 字样 {uniq_hits} 处（期望 0）")
else:
    infos.append("【红线1】DDL 全文件 UNIQUE 字样 0 处 MATCH")

# R2 outbox 实体注释仅 music_playlist/music_favorite（读 entity_type 列注释；「；」后为显式排除清单=合规）
ent_line = re.search(r"entity_type\s+TEXT NOT NULL,\s*--\s*(.+)", SQL)
if not ent_line:
    fail("【红线2】sync_outbox.entity_type 缺实体登记注释")
else:
    reg = ent_line.group(1).split("；")[0]  # 分号后=排除清单
    tokens = set(re.findall(r"music_[a-z_]+", reg))
    if tokens != {"music_playlist", "music_favorite"}:
        fail(f"【红线2】outbox 实体登记集合不符：{sorted(tokens)}（期望恰 music_playlist/music_favorite）")
    else:
        infos.append("【红线2】outbox 实体登记恰为 music_playlist/music_favorite，其余明示非同步 MATCH")

# R5 参考稿列零出现
for col in ["year", "genre", "lyrics_key", "bitrate", "sample_rate", "channels"]:
    if re.search(rf"\b{col}\b", low):
        fail(f"【红线5】参考稿冗余列 {col} 出现")
    else:
        infos.append(f"【红线5】参考稿列 {col} 零出现 MATCH")

# R6 TXT_NOW 零残留
if "TXT_NOW" in SQL:
    fail("【红线6】DDL 残留 TXT_NOW 占位")
else:
    infos.append("【红线6】TXT_NOW 占位零残留 MATCH")

# R6b created_at/updated_at 显式 NOT NULL
for t in ["music_track_cache", "music_artist_cache", "music_album_cache", "music_favorites", "music_playlists", "music_playlist_tracks", "music_play_queues", "lyrics_cache", "music_scan_state"]:
    ddl_t = con.execute("SELECT sql FROM sqlite_master WHERE name=? AND type='table'", (t,)).fetchone()[0] or ""
    for col in ["created_at", "updated_at"]:
        cm = re.search(rf"\b{col}\b[^,\n]*", ddl_t)
        if cm and "NOT NULL" not in cm.group(0).upper():
            fail(f"R6b {t}.{col} 未显式 NOT NULL")

# R3 scan_state 单行 CHECK + status 闭集
try:
    con.execute("INSERT INTO music_scan_state (id, status) VALUES (2, 'idle')")
    fail("【红线3】scan_state 第二行插入未被拒（缺单行约束）")
except sqlite3.IntegrityError:
    infos.append("【红线3】scan_state 单行 CHECK(id=1) 生效（第二行实插被拒）MATCH")
try:
    con.execute("INSERT INTO music_playlist_tracks (playlist_id, track_id, position) VALUES ('p1','t1',1)")
    con.execute("INSERT INTO music_playlist_tracks (playlist_id, track_id, position) VALUES ('p1','t1',2)")
    infos.append("D-MUS-03 重复入队容忍：同 (playlist,track) 两行并存 MATCH")
except sqlite3.IntegrityError as e:
    fail(f"D-MUS-03 重复入队被拒：{e}")
try:
    con.execute("INSERT INTO lyrics_cache (track_id, source) VALUES ('t9','badsrc')")
    fail("lyrics source 闭集未生效")
except sqlite3.IntegrityError:
    infos.append("lyrics source 闭集生效 MATCH")

print("=== #153 对单结果 ===")
for i in infos:
    print(f"  OK  {i}")
for w in warns:
    print(f"  WARN {w}")
for f in fails:
    print(f"  FAIL {f}")
print(f"\n判定：{'PASS' if not fails else 'FAIL'}（infos={len(infos)} warns={len(warns)} fails={len(fails)}")
sys.exit(1 if fails else 0)