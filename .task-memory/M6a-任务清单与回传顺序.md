# M6-a 任务清单与回传顺序（music.db 缓存层绿地）

> 编号口径与 `M6-任务清单与派工要点.md`（b3f9c6b）一致；本文件记录 #152~#155 执行与回传顺序。

## 执行链（2026-11-29 上午，全部完成）

| # | 事项 | 执行者 | 证据 |
|---|------|--------|------|
| 151 | M6 启动：xtask B3 sqlx 豁免扩列 MUSIC + hermitix-music db 依赖面预置 | 主理人 | f81c235（conflicts 10/10、check/fmt 过） |
| — | 派工单要点核齐 + 派工筹备档案 | 主理人 | b3f9c6b |
| — | DDL 期望集独立提取（12 对象/列/索引/CHECK/六红线，源=03 §4.3 行 419~586） | 主理人 | 1aa79d1（`.task-memory/M6a-ddl-expected.json`） |
| 152 | music-db-worker 施工（20m44s）+ 自验回信 | music-db-worker | 9 文件 +2461/-2，四门禁自报全绿 |
| 153 | 对单核验（磁盘 vs 派工单 vs 独立期望集） | 主理人 | `m6a_verify_ddl.py` → PASS 50 项/0 FAIL |
| 154 | 独立四门禁复跑（不采信工人自跑） | 主理人 | fmt clean / clippy exit=0 零告警 / test 17-17 / xtask conflicts 10-10 |
| 155 | 收口回填（00/档案/日志/双门禁）+ 两笔提交 | 主理人 | b161c7b（施工）+ 本笔 |

## 派工单四红线 → 核验判据对照

1. **禁唯一索引**（playlist_tracks 忠实镜像 D-MUS-03）→ R1：全文件 UNIQUE 字样 0 处、PRAGMA index_list（剔 PK 隐式）后该表两索引均非唯一、冒烟重复入队 2 行+remove 一次删 2 行。MATCH。
2. **outbox 实体白名单**（仅 music_playlist/music_favorite）→ R2：entity_type 列注释分号前注册集合恰两实体，其余实体注释明示非同步。MATCH。
3. **scan_state 单行+双 CHECK**（与 vision {paths?}→{started} 异步态不同构、注释禁互抄）→ R3：CHECK(id=1) 第二行实插被拒 + status IN ('idle','running')；注释逐条查无 vision 残留。MATCH。
4. **TXT_NOW 全展开**（禁占位残留）→ R6：grep=0；created_at/updated_at 显式 NOT NULL 逐表正则核。MATCH。

另核 R4（items 六列+domain 字面量+cover_thumb_id←cover_key）/ R5（format 无 CHECK、参考稿六列零出现）均 MATCH。

## 工人偏差 5 条 → 主理人复审结论（全部判合理）

1. outbox 四函数置于 mod.rs：派工单文件清单无 outbox.rs，§5.1 公共件同 schema_version 归 mod.rs 系范本口径（media/vision 同构），非范围蔓延。
2. created_at 镜像列 COALESCE(?, TXT_NOW) 兜底：DDL NOT NULL 不可动，绑 NULL 撞约束；LWW updated_at=MAX(旧,now) 单调不回退（冒烟已钉）。合理。
3. add_track 置 dirty=1（列语义=本地已写待服务端确认）+ playlists 增 list_shared_playlists/clear_dirty：服务 idx_music_pl_shared 有消费点，非臆造。
4. chrono/serde_json 预置依赖真实上岗（now_iso/queue JSON 契约）：消 unused_dependencies 告警，R2 白名单内。
5. rating 越界归业务层（DB 不开 CHECK，服务端实体无该字段）：负例矩阵只钉「列可空+不入 outbox」。归 M6-c 注意项，登记不阻塞。

## 回传顺序（本轮）

1. music-db-worker → team-lead：完工自报（四门禁+DDL 机校）→ **以磁盘核验为准，不采信自报**。
2. team-lead → 磁盘对单（wc 逐符）→ 独立期望集机校 → 四门禁复跑。
3. team-lead → 提交两笔（b161c7b 施工 + 本回填笔）→ 00 §10.4/§10.5 + fusion-refactor 收官段 + 日志。
4. 剩项移交：M6-b client 层派工（口径已于 b3f9c6b 核齐：动词面/DTO 双形态/204×3/分页单点/scan 同步 Result/presign JSON/planned 不在 client 闭合）。