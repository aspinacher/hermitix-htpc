# 交接文档：GTK app 层逐文件审计收官（全域判净，零缺陷）

日期：2026-12-05｜批次：「逐项打磨」指令链第 16 轮（GTK app 层）｜状态：已收官（9 文件 3080 行全覆盖，零功能缺陷；六门禁基线不变）

## 1. 任务目标

ui 收官批登记的下一候选=GTK app 层（app/src 九文件，迄今仅被功能批次触碰）。按已收敛缺陷分类学做逐文件审计并给出全域结论；命中缺陷修复并配证据。

## 2. 完成范围（9 文件 3080 行全覆盖）

- session.rs（452）：登录/注册/登出三执行器（渠道门双形态）、mDNS 发现线程（panic 兜底 Failed 事件）、select 归一化落盘、login/register 同一收口（timeout 统一收口 + 401 人读映射分流 + 会话槽/user_id cell 填写次序）——判净。
- reader.rs（1283）：开书全链（presign 握手筛链 TTL/临期判据 → 下载等待（超时取消）→ 过期重取（限一次）→ open_epub → Loaded）、Repaginate 锚点定位（ANCHOR_CHARS 前缀 + 域 locate_page 回落）、SaveProgress 双写（PUT + 端口投影 + 桥内页号同步）、书签本地累积、TTS 跟读编排（generation 守卫轮询 + 最短发声保护窗 + 出声异常统一停收口）、纯映射族（cache_file_name 路径穿越拒收等）——判净。
- media.rs（497）：请求编排（会话快照/未配置/未登录显式失败）、树写双事件、DeleteCategory 本地基线同调用收敛、批量成功/失败项分流同步、subtree_ids 环防御、display_items 五锁固定序快照——判净。
- learn.rs（295）：Refresh/SelectDeck 双回合（decks 不得回空的选中态保持语义 + card_count 诚实投影）——判净。
- speech.rs（258）：SAPI MTA 单例（unsafe Send/Sync 三条件论证文档化）、毒化恢复锁、旋钮映射纯函数（非有限回落，跨平台可测）——判净。
- settings.rs（85）/ main.rs（241，Q1 批次随读）/ switch.rs（121，Q1-a 批次随读）/ leak.rs（95，P1-6 批次随读）——判净。

## 3. 关键改动与决策

- **本批零代码改动**：13 成员 + app 层 + ui 全域审计至此，app 层未检出功能缺陷（既有缺陷族在前序批次已全部修复并回归）。
- 复核确认的三处既有防护与分类学判据一致：锁毒 unwrap（临界区无 await，同 core/media_key 先例）、多锁固定序（display_items 五锁全同步段无 await，无第二获取点故无死锁面）、Instant::now() 时间源（轮询节奏判据非持久化时钟）。

## 4. 验证方式及结果

- 零代码改动（git 实证：工作区无 .rs 变更）；Rust 侧六门禁基线沿用上批实录（fmt clean、clippy workspace all-targets 0、workspace **1059/0**、xtask 40/40、conflicts 11/11、冒烟 smoke-ok）。
- 本批实测：check_docs 106→107 篇/107 卡 0 违规、audit_trace 0（交接文档 +1）；git diff --stat 机校仅文档/档案笔。

## 5. 已知限制或风险

- 审计判据=静态通读+既有测试网，未做 GTK 交互人工走查（真机回归队列覆盖）。
- app 层后续功能批次（UiMsg 通道终裁、sync 引擎生产接线）会新增审计面，按惯例随批判读。

## 6. 未完成事项

- 「逐项打磨」指令链至此**全部实体收官**（13 成员 crate + ui + app + xtask + scripts/CI + server）。
- 剩项队列（非审计类）：size-gate standard/full 上限校准、W4+ rusqlite 重写批、AppInstaller 更新链/MSI 签名、真机回归队列、Q9 COM-12 强制执行、learn 真实 MySQL 端点级回归。

## 7. 后续接手所需上下文

- 下一贴合「持续打磨」目标的工作面建议（按剩项队列）：①size-gate standard/full 上限实测校准（需 full 渠道 release 构建 + MSI 彩排）；②W4+ rusqlite 重写批（六域 db 层两步走收敛，最大工程项）；③app 层随新功能批次滚动审计。
- 测试基线：workspace 1059/0（app 6 lib）；门禁命令与环境注入见 MEMORY 踩坑段。
