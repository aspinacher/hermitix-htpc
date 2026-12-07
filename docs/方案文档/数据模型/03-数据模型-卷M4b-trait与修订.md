# 03 数据模型 · 卷 M4（§8-§12）

> 母册：03-数据模型详设.md（卷 M1）。前段：卷M3。

## 10. Repo trait 接口面（每域 Db trait 签名级清单）

```rust
pub trait MetaDb {                              // hermitix-cache，rusqlite 唯一栈
    fn settings_get(ns:&str,key:&str)->HermitResult<Option<String>>; fn settings_put(ns:&str,key:&str,val:&str,kind:&str)->HermitResult<()>;
    fn continue_upsert(&[HomeRow])->HermitResult<u64>; fn continue_feed(kind:&str,limit:usize)->HermitResult<Vec<HomeRow>>;
    fn thumb_upsert(&ThumbRow)->HermitResult<()>; fn thumb_lru(domain:&str,cap_bytes:i64)->HermitResult<Vec<String>>;
    fn presign_get(domain:&str,item:&str,purpose:&str,margin:&str)->HermitResult<Option<PresignRow>>; fn presign_put(&PresignRow)->HermitResult<()>;
    fn progress_upsert(&ProgressRow)->HermitResult<()>; fn progress_recent(user:&str,limit:usize)->HermitResult<Vec<ProgressRow>>;
    fn outbox_append(e:&OutboxRow)->HermitResult<()>;                  // 与业务写同库同事务调用方组合
    fn cursor_read(entity:&str)->HermitResult<i64>; fn cursor_advance(entity:&str,c:i64,full_resync:bool)->HermitResult<()>;
    fn ledger_write(&LedgerRow)->HermitResult<i64>;                   // 迁移/导入台账（§6.4）
    fn quick_check(scope:&CheckScope)->HermitResult<IntegrityReport>; fn rebuild(scope:&CheckScope)->HermitResult<IntegrityReport>;
}
pub trait LobbyDb {                             // 域内隐藏 trait：sqlx 0.8 首发 / rusqlite 重写后替换，方法集不动
    fn list_games(&GameFilter)->HermitResult<Vec<GameRow>>; fn toggle_favorite(user:&str,game_id:&str)->HermitResult<bool>;
    fn playtime_stats(&StatsRange)->HermitResult<Vec<DayTotal>>; fn upsert_steam_game(&SteamRow)->HermitResult<()>;
    fn set_game_tags(game:&str,tags:&[&str])->HermitResult<()>;      // tx/savepoint 语义两栈对齐
    fn outbox_collect(limit:usize)->HermitResult<Vec<OutboxRow>>; fn outbox_mark_pushed(ids:&[i64],batch:&str)->HermitResult<u64>;
    fn apply_and_save(changes:&[ChangeDto])->HermitResult<ApplySummary>;  // LWW + version 抬升 + conflicts 分流（§5.3）
    fn conflicts_list()->HermitResult<Vec<ConflictRow>>; fn conflict_resolve(id:i64)->HermitResult<()>;
}
pub trait DomainDb {                            // media/vision/music/book 各自的域 facade（库=rusqlite，方法同构）
    fn items_page(&ItemFilter)->HermitResult<Vec<ItemRow>>;           // 喂 items 视图，COM-04/11 钩子
    fn upsert_projection(&[ItemRow])->HermitResult<u64>;              // 通道 A 刷新，服务端为真相
    fn outbox_append(e:&OutboxRow)->HermitResult<()>;
}
```

**双栈映射（lobby 专属，其余域 rusqlite 单栈）**：

| 面 | sqlx 0.8（首发） | rusqlite 0.29（重写后） |
|----|------------------|-------------------------|
| 连接 | SqlitePool + `block_on` shim（actor 线程，db-03 §6.1 过渡债） | r2d2 池 + CachePool ATTACH |
| 查询 | `query_as` + `#[derive(FromRow)]` | `query_row`/`query_map` + 手写 struct（`row.get::<_,T>(i)`） |
| 事务 | `pool.begin()` | `Connection::transaction()`/savepoint |
| 参数 | `.bind()` 链 | `params![...]`（同序） |
| 迁移 | 6 个 sqlx migrate 文件（保持原文） | SchemaMigrator `fn(&Connection)` 表，user_version 续接 6→7 |
| 错误 | `sqlx::Error` → 适配 `HermitError` | `rusqlite::Error` → 同 |

验收红线不变：重写前 hermit-db 5 个测试文件（games_ui/steam_items/tags/local_cover/stats）全绿；golden-fixture 差分（同一 fixture 库两实现跑 N 条读查询比对 JSON）。

## 11. 对旧料修订清单（db-01~04 逐条）

| # | 旧料 | 结论 | 修订/理由 | 影响面 |
|---|------|------|-----------|--------|
| R-01 | db-01 D1/D2/D5：6 文件、r2d2、WAL 基线 | **确认** | 与 02 §2.4/§3.1 一致 | 无 |
| R-02 | db-01 §0.1「ATTACH 后永不 DETACH」 | **修订**→load ATTACH/unload DETACH + checkout 补齐 | 02 §4.2 铰删是权威；DETACH 释放句柄利好 N7 | CachePool API、unload 时序单测 |
| R-03 | db-01/02：outbox/sync_state 仅 lobby.db | **修订**→每库各一份 sync_outbox（meta+5 域），游标集中 meta.sync_state | WAL 主库下跨文件事务无 super-journal 原子性（§1.5 官方实证）；02 §5.5「同一事务」按同库同文件落地 | 同步 worker、§5 DDL |
| R-04 | db-02 §2.4：播放进度键含 device_id 疑问 | **确认更正**：键=(user_id,domain,media_id)，device_id 仅诊断列 | 服务端 uk=(user_id,item_id) 实证 | meta DDL 已定 |
| R-05 | db-02：fav/标签仅 lobby；music_favorite 折叠 tracks.favorite | **确认** | 跨域收藏表无来源，不发明 | 无 |
| R-06 | db-02：media 本地投影表 T1 存疑 | **确认设投影表**（media_items） | 首屏离线可渲染（N1/N11），服务端刷新为真相；原「纯网络列表」在飞行模式不可验收 | media.db |
| R-07 | db-02 端口 47830 基线 | **修订**（db-04 §3 已记）→47850 | 避 legacy 段，02 §5.2；**2026-11-27 已终签** | registry DDL |
| R-08 | db-02 lobby dup 无唯一约束、outbox 无重试预算、device_id='self'、sync_cursor 标量、删改为硬删 | **确认修订并落 DDL** | 分别落 uk_fav/uk_tag、attempts/last_error、真实 device_id、sync_state、软删保留期 | §4.5/§5 |
| R-09 | db-03：迁移四通道 + ledger + dry-run + 对账 | **确认**（§6.2 全量承接） | 与 02 §4.4 红线兼容 | 无 |
| R-10 | db-03 §6.4 S1 协议缺陷 | **确认**，DB 侧按单数实体名 + entity_id 设计（§5.2） | 客户端适配优先，服务端兼容选项待后端+PM 终裁 | §5 |
| R-11 | db-04：五级配额 / 回收站 30 天 / kid 只存时间戳 / keyring 命名空间化 | **确认并扩容一档**：office 2GB 行入列（办公域立项）→ 六级 | 与 02 §7 安全边界一致 | §7.1/§9 |
| R-12 | db-01 §6 AI 预留（vectors.db + embedding_models + items.search_blob） | **保留为设计预留，本期不建** | P0 无语义检索功能点；预留不变更域库形态 | 无 |

**待契约盘点项（阻断对应域建表，不阻断 meta 侧闭环）**：①music.db 表清单已定（§4.3），字段口径以 04 §4.3 model 类直读为唯一来源——Track `{id,albumId,userId,objectKey,fileSize?,title,trackNo?,format,durationSeconds?,createdAt,artistName?,albumName?}`（year/genre/cover_key/lyrics_key/bitrate/sample_rate/channels/rating 服务端实体不存在），M4 复核收口、MUS-04 评分/标签与 MUS-05 音质版本承载【04 #17 待盘点】；②book.db 表清单已定（§4.4），字段口径以 04 §4.4 为唯一来源——Book `{id,userId,title,author:str?,format:"pdf"｜"epub",objectKey,fileSize,createdAt}`、ReadingProgress `{id,userId,bookId,position:str,percent:i32,updatedAt}`（series/isbn/cover_key/authors 数组/cfi/chapter 命名均不存在；`/api/authors/{id}`、`/api/books/{id}/cover` 为幽灵路由已剔除），M5 复核收口、bookmarks 同步位置【04 §4.4 修订注：待契约盘点】；③media versions/episodes（MED-06）与 chapters（MED-15）列；④lobby catalog/admin 两新功能点（LOB-25/26）的本地投影表是否需要；⑤缩略图 512MB cap 基线【B-20 已终签】；⑥端口基线 47850【2026-11-27 已终签】；⑦learn.db 表清单已定（§4.6，字段口径=学习域架构稿 §L1.1 实体表 + §L5.2 V2 DDL 草案 + B7 盘点 11 端点实证），v1.1 存储裁决投影（SM-2=离线缓存排期 + 重连 LWW 收敛 + 服务端终态权威）**2026-11-27 已终签（SM-2）**、LMS 18 端点族服务端先行（T-LEARN-05）；⑧files.db 表清单已定（§4.8，绿地无 verified 契约行），路由数与 s15 门禁 `min_rows` 待后端实测定稿（Q-FM-1）、分片 `part_size` 默认 16MB【待实测：S3 Multipart 单部件 5MB~5GB】、软删形态 Q-FM-3 默认登记表软删 + S3 延迟清除。注：四份基线无独立文件（team-lead 已全工作区核查），04 卷即唯一字段级事实来源（model 类直读、已实证 L2 + Java 源码行号）。

## 12. 待确认

1. S1 服务端复数兼容 vs 客户端适配终裁（后端 + PM，见 §11 R-10）——DB 侧已可吸收，勿阻塞 lobby 迁移。
2. kid PIN 本地化方案（服务端优先；本地 argon2id 需依赖 ADR，Phase 2）；其余盘点/基线项见 §11 待契约盘点清单。
3. 字段口径落定（04 §4.3/§4.4 model 类直读、已实证 L2 + 源码行号，S1.5 B9/B10 后 music/book 已实测重订）：music Track/book Book 与 ReadingProgress 按 §4.3/§4.4 定稿字段清单执行（B9/B10 盘点差异 D-MUS-01/02/03、D-BOO-01/02 处置口径已逐条落入两节差异清单）；残留待盘点=book progress position 字符串语义【04 #18】、MUS-04 评分/标签与 MUS-05 音质版本承载 + 艺人/专辑封面派生【04 #17】、上传上限 uploadMaxBytes【04 #18】、bookmarks 同步位置已裁为 planned 12 端点族（服务端先行，T-BOO-04）；vision photos 字段口径以 04 §4.2 为准。admin 端点 405 系 ProGuard 连字符注解被剥（解释见程不宕 04 §1.4）非端点缺失，盘点时勿误判为无端点。
4. office.db 缓存库口径待办（架构稿 §O3.5/§O10，不阻断 §4.7 施工）：ADR-OFF-01 同步白名单（office_* 三实体）+ 服务端 `SUPPORTED_ENTITIES` 注册 + B-16 同批解决前，v1 停发 push（outbox 本地堆积带 base_cursor）；ADR-OFF-02「office 进程内不 DETACH」是否全域推广（§1.3 office 先行口径）；OFF-Q6 单文档 `blocks_json` ≤8MB【待实测】由 QA 实测后可能回调（回调=注释数值，不动列型）。
5. learn.db/files.db 定稿后待办（不阻断 §4.6/§4.8 施工）：学习域 v1.1 存储裁决投影已于 2026-11-27 终签（SM-2 权威位口径=离线缓存排期+重连 LWW 收敛+服务端终态权威；原「客户端权威」回退路径不再适用）；ADR-LRN-01（LMS 13 镜像表开写 + 同步白名单扩容）与 ADR-FM-01（file_* 实体注册）随各自服务端端点落地；LEARN-G10 的 V2 ADD COLUMN（rev/updated_at/deleted_at）落地后回填 `server_rev/server_updated_at` 并切正常 LWW；files 绿地期仅缓存壳 + mock 联调，Q-FM-1 路由数实测后回填 s15 门禁 `min_rows`。



