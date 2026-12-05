# 交接记录：vision 契约口径收敛（D-VIS-03 修复后收口 + 行号漂移校正）

> 批次：RT-8（第 14 轮 SEC 批后续收敛笔）｜日期：2026-12-02｜零服务端变更、零表变更、零功能变更（纯注释/文档口径收敛）

## 1. 任务目标

SEC-01（commit `bc3b231`，服务端 `albumPhotos` 补属主校验）落地后，按缺陷清单 §2 ③ 明示的「修复后同步刷新各域盘点稿 server_ref 与 04 卷契约段（diff 条目可关）」执行 vision 域口径收敛：

1. 客户端 `albums.rs` 五处陈注释（自述「服务端修复后本注释随之收敛」已到期未执行）收敛为修复后口径；
2. `契约盘点.md` 第 9 行（`/api/vision/albums/{id}/photos` GET）diff→verified，diff_ids 清空、错误码补 403/404；
3. 因 SEC-01 +9 行插入导致的下游 handler 行号漂移全量校正（表内 17 处 + §4 D-VIS-01 1 处 + `noContent()` 5 处）；
4. `基线快照-v1.json` VISION-10 条目与 status_summary 同步；
5. 缺陷清单补修复状态回填节；主文档历史段加回溯注记。

## 2. 完成范围（8 文件）

| 文件 | 变更 |
|---|---|
| `hermitix-htpc/crates/hermitix-vision/src/albums.rs` | 5 处陈注释收敛（模块头/契约锚/实体 doc/`fetch_album_photos` doc/测试 doc）：404 缺失/403 非属主/200 属主 + `VisionEndpoints.java:718-731` + 「服务端已收口、客户端不本地补校验只如实呈现」 |
| `hermitix-htpc/crates/hermitix-vision/src/trash.rs` | D-VIS-01 证据行号 1070-1095 → 1079-1104 |
| `docs/需求文档/领域细分/图片领域/契约盘点.md` | ①L54 行转 verified；②17 处 handler 行号校正；③§1 `noContent()` L715/764/827/885/1000 → L715/773/836/894/1009；④§1 判据 D-VIS-03 历史化；⑤§2 结论 42/3 → 43/2；⑥§4 D-VIS-01 行号、§4 D-VIS-03 改「已修复（SEC-01/bc3b231）」三段式；⑦§5 自验块补 status_summary 与 404/403 双断言；§5 门禁登记说明按 DOMAINS 现状（vision 已注册 `gate:"M2"`）订正 |
| `docs/需求文档/领域细分/图片领域/基线快照-v1.json` | VISION-10：status diff→verified、diff_ids []、error_codes +403/404、entity_naming 新文案；status_summary 42/3/0 → 43/2/0；baseline_source 与 notes 的 D-VIS-03 表述同步 |
| `docs/需求文档/领域细分/通用基础/服务端属主校验与隔离缺陷清单.md` | SEC-01 证据行改「修复前 718-722 / 修复后 718-731」；新增 §3 修复状态回填（SEC-01/02/03/04/06 已修复、05/07 未修复） |
| `docs/方案文档/总体方案/00-主文档-项目交付方案.md` | L618 历史段「D-VIS-03 越权读面照发」加回溯注记（SEC-01 已修复，RT-8 收敛） |
| `docs/质量保证/管理汇报/机器校验.json` | 门禁副产物刷新（total_docs 74→77，与 check_docs 实测一致） |
| `.workbuddy/memory/MEMORY.md` | 全量收敛重写（10k+ → 3.5k 字符）：硬规则/架构裁决/进度基线/剩项四段式 |

## 3. 关键改动与决策

- **status 翻转判据**：D-VIS-03 的 diff 驱动项=服务端越权读面，服务端已修复（SEC-01 端点级回归 `VisionAlbumOwnershipTest` 非属主 403/属主 200）→ 按缺陷清单 §2 ③「diff 条目可关」降 verified；非因客户端侧改动翻转，历史判据在 §1 保留形态。
- **行号漂移权威映射表**（脚本对 `VisionEndpoints.java` 括号配平实算 handler 区间，按行内 path+method 逐行锚定）：
  - 未受影响（SEC-01 hunk 之前）：scan 123-129/dates 133-142/timeline 144-166/gallery 族 174-600/galleryTags 338-344/createGalleryTag 346-369/deleteTag 385-399/photoTags 403-414/setPhotoTags 417-446/removePhotoTag 448-462/renameAlbum 615-634/thumb 637-656/original 661-677/albums 678-681/createAlbum 683-697/deleteAlbum 699-716。
  - +9 漂移（18 处引用全部校正）：albumPhotos 718-722→**718-731**、addAlbumPhoto 724-747→**733-756**、removeAlbumPhoto 749-765→**758-774**、categories 769-772→**778-781**、createCategory 774-788→**783-797**、updateCategory 790-812→**799-821**、deleteCategory 814-828→**823-837**、markCategoryPhotos 831-868→**840-877**、unmarkCategoryPhoto 870-886→**879-895**、photoDetail 890-905→**899-914**、createAnnotation 922-964→**931-973**、listAnnotations 908-920→**917-929**、convertPhoto 1005-1045→**1014-1054**、uploadPhoto 1049-1067→**1058-1076**、thumbSource 1097-1128→**1106-1137**、deletePhoto 1070-1095→**1079-1104**、updateAnnotation 966-984→**975-993**、deleteAnnotation 986-1001→**995-1010**。
  - 路由注册块 L64-118 在 hunk 之前 → 45 个 `server_ref`（`Xxx.java:N-N`）全部仍有效，未动。
  - `noContent()` 实测 5 处：L715/773/836/894/1009。
- **12 列格式保持**：数据行无末列竖线（split('|')=13 段）、`server_ref` 纯 `Xxx.java:行号-行号`、diff_ids 与 status 互斥、sample 全 null、「## 差异明细」节字面存在——s15 gate 预对齐不被破坏。
- **客户端纪律不变**：属主隔离由服务端收口，客户端不本地补校验（沿用同文件 renameAlbum/deleteAlbum 既有口径：非属主 403→`VisionError::Forbidden`、缺失→`NotFound`）。
- **踩坑**：① Edit 工具匹配失败=我凭记忆补了行尾竖线（实际无末列竖线），以 python 逐段打印核对 13 段后再改；② python 全量重写文件曾误转 CRLF（HEAD blob 实为 LF、工作副本 CRLF 系 autocrlf 检出渲染）→ 已还原 LF 并以内容级 diff（86/86）核验，无全文件噪声；③ 中文目录名 `管理汇报` git add 路径传递失败 → 用 `git add -u` 规避。

## 4. 验证方式及结果

- `cargo fmt --all -- --check`：净。
- `cargo clippy --workspace --all-targets`：0 告警。
- `cargo test --workspace`：**919/919**（与 RT-7 基线持平，零功能变更）。
- `cargo test -p hermitix-net --test s15_contract_gate`：2/2 PASS（vision `gate:"M2"` 未入本轮扫描，12 列预对齐保持）。
- `check_docs.py`：77 文档 / 107 卡 / PASS 0 违规；`audit_trace.py`：107 卡 / PASS 0 问题。
- `xtask conflicts`：11 条 PASS；`xtask test`：32/32。
- 文档自验块实测：`grep -c "^| /"` = 45；JSON `endpoint_count` 45/len 45；`status_summary` {'verified': 43, 'diff': 2, 'gap': 0}；`sed -n '718,731p' ... | grep -cE 'ApiException.ErrorCode.(NOT_FOUND|FORBIDDEN)'` = 2。
- 冒烟：零代码行为变更（仅注释与文档），不触发三模式冒烟。

## 5. 已知限制或风险

- SEC-01 同族未裁项仍在：addAlbumPhoto 对非属主向他人相册/图库加照片的可见性（交接 §9 剩项，P2 观察）。
- vision 仍 `gate:"M2"`：s15 门禁尚不扫 vision 行，翻起为 M0 前不会因行数/单边落盘报红——已按 DOMAINS 现状在 §5 订正说明，翻起时应直接过检。
- 机器校验.json 为门禁副产物（每跑刷新），后续每笔仍会有 stat 噪声，处置口径不变。

## 6. 未完成事项

- 04 卷契约段无 albumPhotos handler 行号引用（仅路由枚举行），无需刷新——已核验。
- `.task-memory/fusion-refactor.md` 档案笔并入本提交后续追加（历史档案，不改写既有判据）。

## 7. 后续接手所需上下文

- SEC-01 服务端现状：`VisionEndpoints.java:718-731`（findById 缺失 404 → 非属主 403「仅相册所有者可查看」→ json(200, listPhotos)）。
- 行号漂移根因：任何落在 718 之后的 handler 引用均已 +9；后续若再改 718 之前代码导致行号变化，须重跑「handler 区间实算 vs 文档引用」脚本机校（本次脚本形态可复用 `target/scan_handlers.py`）。
- 客户端错误映射：`net_to_vision`：404→`VisionError::NotFound`、403→`VisionError::Forbidden`（`client/mod.rs:104+`）。
- 门禁基线：workspace 919、ui lobby+book 65、learn 107、xtask 32、check_docs 77/107、s15 2/2。