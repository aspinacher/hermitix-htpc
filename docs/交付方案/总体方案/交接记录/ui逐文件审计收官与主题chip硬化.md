# 交接文档：hermitix-ui 逐文件审计收官（D-UI-02 主题 chip 索引硬化 + 全域判净）

日期：2026-12-05｜批次：ui 打磨轮收官（承接《ui审计开局与媒体键会话修复.md》）｜状态：已收官（16 文件全覆盖，D-UI-01/D-UI-02 两修，workspace 1059/0 六门禁全绿）

## 1. 任务目标

完成 hermitix-ui 全 16 文件逐文件审计（开局批完成 8 文件 + 模式机扫，本批收尾装配层与剩余文件），按已收敛缺陷分类学（panic 面/算术与转换/状态机守卫/写口校验/静默数据损坏/无界增长/注释与代码不符）给出全域结论；命中缺陷修复并配红绿证据。

## 2. 完成范围（本批新增通读）

- reader.rs 装配层全量（build_aa_panel/build_tts_panel/drawer_header 工厂 + wire 全信号接线 + render_segments/toc/bookmarks/progress/sync_tts_panel）：判净。
- media.rs 装配层全量（build + wire + render_tree/tree_category_row/render_items/rebuild_targets/render_stats + 冒烟钩子族）：判净。
- preferences.rs（206 行）：判净。
- server_settings.rs（261 行）：判净。
- lib.rs（101 行）/ error.rs（39 行）：判净 + 1 处失实注记订正。
- **至此 hermitix-ui 16 文件 10861 行全覆盖**，全域功能缺陷合计 2 项（D-UI-01 开局批、D-UI-02 本批）。

## 3. 关键改动与决策

- **D-UI-02（reader.rs 主题 chip 裸索引 → zip 收编，硬化）**：wire 与 sync_aa_panel 两处 `for (index, chip) in self.theme_chips.iter().enumerate()` 后 `ReaderTheme::ALL[index]` 裸索引——chips 由 `ALL.map` 生成故当前恒在界内，但两表一旦漂移（增删主题忘改 chips 字段类型）即越界 panic。改 `.zip(ReaderTheme::ALL)` 截断语义：漂移时降级（少数 chip 不接线/不高亮）而非 panic。零行为变化（等长场景语义不变），无红态可演（不可达输入域的漂移防护），证据=编译+既有测试+冒烟全绿。
- **lib.rs 注记订正**：run() doc 参数计数「共 9」实为 12（漏计 storage/initial_domain/on_save_domain 三接线性增长）——注释与代码不符族，同批订正。
- **判非缺陷登记（不改）**：media.rs `16 * category.depth as i32`（树深来源为服务端分类层级，不可达溢出）；reader `view.chapter + 1`/`segment_index + 1`/`*start as i64 + 1` 与 login `index as u32 + 1`（数据源为分页产出/列表长度/冒烟钩子的不可达输入域）；pages.rs `PAGES[..7][1..6][7..]` 常量切片（PAGES 形状由两条对账测试钉死：len==9/domain_entries==7）；media_key Mutex 锁中毒 unwrap（同 core guard 先例，临界区仅 Option 操作）。

## 4. 验证方式及结果

- 六门禁：fmt clean；clippy workspace --all-targets 0 告警；workspace 测试 **1059/0**（29 目标；media_key 新回归 + ui 87）；xtask 40/40；conflicts 11 条 PASS；check_docs 105 篇/107 卡 0 违规、audit_trace 0。
- 冒烟（隔离数据目录）：模式 1 smoke-ok（Aa 面板/主题 chips/翻页/跟读/媒体键全链在列）。
- 无新增单测（D-UI-02 为等语义硬化，不可达输入域无红态可演——不开虚假绿测试）。

## 5. 已知限制或风险

- 审计判据=静态通读+既有测试网，未做 GTK 交互层的人工走查（视觉/触达路径）——既有真机回归队列覆盖。
- 若后续 `ReaderTheme::ALL` 增删主题，zip 截断会令 chip 与主题静默少一项——届时应同批补 chip 数量与测试（当前无漂移）。

## 6. 未完成事项

- 真机回归队列（P-TTS-01/P-RT-20/P-BOO-12 等）不变。
- size-gate standard/full 上限校准、W4+ rusqlite 重写批、AppInstaller 更新链/MSI 签名等既有剩项不变。

## 7. 后续接手所需上下文

- hermitix-ui 审计至此收官；下一「逐项打磨」候选=GTK app 层（app/src 六文件：main/session/media/reader/learn/speech/switch/settings/leak）与 docs 门禁脚本本体的历史轮次已交付，按剩项队列推进。
- 测试基线：ui 87 lib + workspace 1059/0；门禁命令同前（env 注入见 MEMORY 踩坑段）。
