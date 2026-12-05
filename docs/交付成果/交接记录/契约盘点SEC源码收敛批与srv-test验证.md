# 交接文档：契约盘点 SEC-02/03/04/06 源码收敛批 + srv-test 规则 11 前置验证

日期：2026-12-05｜批次：B2 审核登记待办闭环（源码重测→三元组收敛）｜状态：已收官（五门禁全绿，144 篇在役）

## 1. 任务目标

闭环审核 sweep 批次 3b 登记的重大待办：music/book 契约盘点三元组（md+JSON+README）未随 SEC-02/03/04/06 服务端修复收敛——按服务端源码实测逐域闭环；并完成 AGENTS 规则 11 远程测试机前置验证。

## 2. 完成范围

**srv-test 前置验证（规则 11）**：root@10.110.120.10 SSH 免信✓/`/data` 可写✓/Docker 29.10.1✓/939G 空闲✓（OS 级 OpenSSH BatchMode；本会话工具集无 remote_ssh_*，插件通道可用后优先）。

**music 域收敛（SEC-02/b011aa6 源码实证）**：
- 读路由 5 行 D-MUS-01→verified：TrackMapper.xml:19/33/51（getByIdVisible/findByAlbum/list 带 user_id）、ArtistMapper.xml:11-14 与 AlbumMapper.xml:11-13（music_track EXISTS 派生可见）；
- 歌单三写属主校验→verified：MusicEndpoints.java:180-187/196-204/217-225 均 `playlist==null || !userId.equals(playlist.getUserId())`→404，类注释 :35 明载「非属主=不可见=404（music 契约表无 403）」；
- D-MUS-03（重复入队/一次删全部）=SEC-05 裁决不改项，保留 diff 单编号（POST/DELETE tracks 两行 diff_ids 只留 D-MUS-03）；
- 三元组同步：盘点 §1 判定细则+§3 表 8 行+差异明细三段+自验计数 → 12/2/1；JSON status_summary+8 行；README 域行。

**book 域收敛（SEC-04/06/5965d40 源码实证）**：
- 读路径 3 行 D-BOO-01→verified：BookMapper.xml:11 findByIdVisible、:31-33 searchVisible；BookEndpoints.java:118/131 改走 findByIdVisible；
- upload dedup D-BOO-02→verified：:74 searchVisible(userId,…) 只比本人书架；类注释 :30-31 明载属主隔离口径；
- 三元组同步：盘点判定结论+§3 表 4 行+差异明细两段 → 6/0/0；JSON status_summary+4 行；README 域行；缺陷清单 SEC-02/03 与 SEC-04/06 行补收敛回填指向。

## 3. 关键决策与口径

- **收敛判据=服务端源码实测**（mapper SQL + endpoint handler + 类注释），不凭修复声明文档互推——music 的 ArtistMapper.findById 无 user_id 列系表结构事实（派生可见），已在行内注明区分；
- **裁决不改项保留 diff**：D-MUS-03 按 SEC-05「不改」裁决保留 diff 单编号（不因同路由其他缺陷修复而消失）；D-VIS-01 先例一致；
- **回滚通道**：两域 §1 均注明「若产品后续裁家庭共享库，按修订流程回滚本收敛（T-BOO-07 留证）」——收敛是可逆的文档动作。

## 4. 验证方式及结果

- 五门禁全绿：check_docs 144/107 0 违规、audit_trace 0 问题、proto 三脚本 PASS。
- 源码证据链：music 3 mapper 文件 + endpoint 类注释/4 处 handler；book 1 mapper + endpoint 类注释/5 处 handler——逐行读取实证。
- JSON 机读复算：music 12/2/1、book 6/0/0 与 md 表逐行一致（status 互斥）。

## 5. 已知限制或风险

- 本批为**源码层**收敛；SEC 修复的运行时回归（mockito/真实 MySQL）未执行——属 srv-test 远程机就绪后的下一批（规则 11 前置已扫清）；
- 服务端「404 vs 403」口径统一定义仍未决（music/book 类注释均按 404=不可见，learn G16 通例同——已在缺陷清单登记待统一定义）。

## 6. 未完成事项

- SEC 修复的运行时契约回归（落 srv-test 远程机：mockito 套件 + 真实 MySQL）；
- 服务端 404/403 统一定义；B2b 战略层加深（待评审）；用户文档四卷（M6+）；代码线（MEMORY）。

## 7. 后续接手所需上下文

- 关键文件：需求文档/领域细分/音乐领域/契约盘点.md（12/2/1）+基线快照-v1.json；书籍领域/契约盘点.md（6/0/0）+基线快照-v1.json；通用基础/服务端属主校验与隔离缺陷清单.md（SEC-02/03/04/06 收敛回填行）；docs/README.md 两域行。
- 源码锚点：`hermitix-htpc-server/plugins/music/.../{TrackMapper,ArtistMapper,AlbumMapper,PlaylistMapper}.xml`、`MusicEndpoints.java:35/180-225`；`plugins/book/.../BookMapper.xml:11/31-33`、`BookEndpoints.java:30-31/74/118/131/150/161`。
