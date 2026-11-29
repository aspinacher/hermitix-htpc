# M5-c learn 业务层：任务清单与回传顺序

> 编制：team-lead（高屋建）｜时间：2026-11-29 07:40
> 用途：learn-business-worker 施工期的唯一对单底稿——任务卡、回传顺序、金样终版、门禁速查一页收拢。
> 关联：任务卡 #139（T1 施工）、#148（T2 对单）、#149（T3 门禁）、#150（T4 提交回填）；派工单原文见会话记录。
> 机校基线：HEAD=3c692a1，git 130 笔、领先 gitee 147 笔（3c692a1 时值，回填时重取）。

---

## 1. 当前节点

- **前工人（learn-business-worker）失联中断**（未回传，磁盘停在 sm2 255/decks 664/cards 764 行，review/stats/mirror 仍为 stub）。主理人已处置：①磁盘取证——三模块质量合格（金样更正格 (250,10)g3=(265,34) 已正确落在 sm2 单测）；②主理人亲自跑 `cargo fmt -p hermitix-learn` 机械归一（仅换行级样式）+ 复跑测试 **75 lib + 4 smoke 全绿、fmt clean**；③原工人不在现役名册（无法原地续跑）→ **已续派 learn-business-worker-2** 补齐 review/stats/mirror 三模块（派工单含全部硬锚：金样矩阵/D-LEARN 口径/db 与 client 函数签名/三模块验收/纪律/四门禁）。
- **worker-2 中断后再续派（2026-11-29 08:20）**：团队运行被用户取消后恢复——磁盘复查三 stub 仍 18/14/18 行 0 测试（worker-2 未落盘任何成果）；按稳定名向 learn-business-worker-2 发唤醒信（含原任务全部硬锚复述），但系统名册确认该成员未注册（已知成员止于 vision-client-worker，两任 learn 工人均不在册）→ 无法证实存活，唤醒信仅作兜底。按既定「失联=磁盘取证→续派 fresh worker」模式**已续派 learn-business-worker-3**（任务卡 #144~#146 挂其名下；#142/#143 decks/cards 已完事实同步闭环 completed）。派工单新增**竞态护栏**：动笔前 wc -l，目标文件 >100 行即停手回信，防 worker-2 若唤醒后双写冲突。
- **T1~T4 全部闭口（2026-11-29，commit 7ab2f54 交付+本回填）**：worker-3 交付三模块（review 1211/15、stats 793/7、mirror 916/7）+主理人唯一豁免授权修复 7 处 err_expect（clippy 1.100 新 lint、cards 5+decks 2 断言体零改）；T2 对单逐项相符、T3 四门禁独立复跑全绿（104/104+4 smoke、fmt clean、clippy all-targets 零告警、xtask 10/10）；T4 两笔提交+本四件回填。机校：HEAD=7ab2f54，b2f4d36 后 132 笔，领先 gitee/main（tip 80cc814）149 笔全未 push（B-13 待外部权限）。**T5/T6 入口**：收官判定与 music/book 域派工筹备（下一会话）。

## 2. 任务清单（T1~T6，按依赖排序）

| # | 任务 | 负责人 | 优先级 | 依赖 | 产出标准（机械可判） | 状态 |
|---|---|---|---|---|---|---|
| T1 | learn 业务层六模块施工 | learn-business-worker | P0 | — | 六文件非空（wc -l 自报+主理人复核）；每模块测试 ≥6；四门禁自报 | 进行中 |
| T2 | 对单核验 | team-lead | P0 | T1 | 金样矩阵逐格核对（含更正格 34）；派工单逐项符/不符清单（写入回执） | 阻塞 |
| T3 | 独立四门禁复跑 | team-lead | P0 | T2 | fmt clean；test 既有 31 db+22 client+4 smoke 全绿+新增；clippy -D warnings 零警告；`cd xtask && cargo run -- conflicts` 10/10 | 阻塞 |
| T4 | 提交+四件回填 | team-lead | P0 | T3 | 交付一笔+回填一笔；机校值重取；00 §10.4 快照、00 §10.5 M5-c 块、fusion-refactor.md 收官段、2026-11-29.md 日志；check_docs/audit_trace PASS | 阻塞 |
| T5 | 收官判定+记忆固化 | team-lead | P1 | T4 | 出口判据全绿清单；MEMORY.md 按需更新 | 阻塞 |
| T6 | 下一里程碑规划（music/book 域） | team-lead | P2 | T5 | 派工筹备（读设计稿+stub+Cargo 依赖面） | 阻塞 |

**T1 验收六边形**（对单时逐项打钩）：① sm2 金样 4×3 全组合单测绿；② decks/cards 非实体包 DTO+本地乐观更新+tombstone UI 兜底+front/back 长度拦截单测；③ review 到期队列本地排序、单会话 ≤100 堆积保护、断点续复不重复出示、双写同事务、drain 退避+死信；④ stats 今日三口径+任意区间+7 天窗口与服务端一致性；⑤ mirror 全量拉取+LWW 纯函数 tie-break+pending 不被冲掉；⑥ 范围边界= LMS 13 表只拉不写、G2 仅本地可单测、零 Cargo 依赖增补。

## 3. 回传顺序与主理人动作

```
T1 worker 回传（SendMessage→team-lead；若身份 bug 则最终输出呈报）
   └─► 主理人 L1：磁盘对单（ls+wc -l 六文件 vs 派工单；金样逐格读单测）
        ├─ 不符 ─► SendMessage 带具体不合格项回该工人（它持有上下文），修正后重走 L1
        │          （全局重派上限 2 轮；超限主理人亲写或向用户报缺口）
        └─ 相符 ─► 主理人 L2：独立四门禁复跑（不信自报，亲自跑）
             ├─ 不过 ─► 同左修正回路
             └─ 全过 ─► L3：统一提交（M5-c 交付一笔）+ 机校值重取
                  └─► L4：回填四件（00×2/档案/日志）+ 双门禁 PASS + 回填提交
                       └─► L5：收官判定 → 任务卡 #139/#148/#149/#150 全部 completed
                            └─► T6 里程碑规划（music/book）= 下一会话入口
```

**纪律要点**：工人一律 Bash heredoc（单引号分隔符）/ASCII 文件名/wc -l 自验/禁 commit/只写六 stub；一切「完成」以磁盘+派工单对单为准（幽灵完成累计 5 起前科）；机校数字回信、缺口上报不臆造。

## 4. 金样矩阵终版（Sm2.java 1:1 复刻，07:37 更正后）

规则：grade 0=忘记（ease=max(130,ease-20)，interval=1）；1=困难（ease-5，interval=round(cur<=0?1:cur*1.2)）；2=正确（ease 不动，interval=cur<=0?1:round(cur*ease/100)）；3=简单（**先更新** ease=min(350,ease+15)，interval=cur<=0?2:round(cur*新ease/100*1.3)）；due_at=now+interval 天；grade>3→Err。

| 预设 (ease, interval) | g0 | g1 | g2 | g3 |
|---|---|---|---|---|
| (250, 0) 首评 | (230, 1) | (245, 1) | (250, 1) | (265, 2) |
| (250, 10) | (230, 1) | (245, 12) | (250, 25) | **(265, 34)** |
| (130, 5) 下限 | (130, 1) | (130, 6) | (130, 7) | (145, 9) |

边界组：上限 (350,10) g3 → (350, 46)；grade=4 → Err；due_at=now+interval（固定 now 逐格断言）。

取整等价性（已机校）：Java `Math.round`=half-up 与 Rust `f64::round`=half-away-from-zero 在正数域同值；金样半边界 45.5→46、6.5→7（f64 精确可表示），34.45→34、9.425→9 远离 .5 无歧义。实现需按 Sm2.java 表达式左结合顺序写 f64。

**勘误留痕**：初版矩阵误将 (250,10) g3 算成 33（误用旧 ease 250 参与 interval），主理人 Python 独立复算发现并按「case 3 先更新 ease」修正为 34；stub doc 头的取整示例句（"32.5→33"）同步改为真实半边界示例（45.5→46、6.5→7）。

## 5. 门禁速查（hermitix-htpc/ 下执行）

| 门禁 | 命令 |
|---|---|
| fmt | `cargo fmt -p hermitix-learn -- --check` |
| test | `cargo test -p hermitix-learn`（既有 31 db + 22 client + 4 smoke 底线全绿） |
| clippy | `cargo clippy -p hermitix-learn --all-targets -- -D warnings` |
| xtask | `cd xtask && cargo run -- conflicts`（xtask 是 workspace exclude，禁止从根 `-p xtask`） |
| 双文档门禁 | `python docs/质量保证/check_docs.py` + `python docs/质量保证/audit_trace.py`（回填后跑） |

## 6. M5-c 之后的未决入口（T6 备料）

- music/book 域（原 M4-beta 口径）；M3+ 剩项（服务端注册 media_mark、WS 触发接线、W4+ rusqlite 重写含 learn 目标栈收敛）；
- B-13 镜像仓 push（待外部权限，本地领先 gitee）；
- s15_contract_gate DOMAINS 未登记 learn（冻结期事项，解冻后补）。