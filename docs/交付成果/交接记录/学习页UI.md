# 交接文档：学习页 UI（批次 RT-10）

日期：2026-12-02 ｜ 批次：RT-10 ｜ 任务卡：#23（task 管理系统）

## 1. 任务目标

学习域页 UI 闭环（**纯 UI 零 app 桥**）：在 GTK 壳层新增「学习」栈页（侧栏独立分组 + 总览快捷入口），呈现卡组清单 → 当前选中卡组卡片清单两级结构；域类型镜像 + 异步桥 Option 占位（`on_request=None`=桥未接线，页内动作给显式未启用反馈，禁假功能）。零服务端变更、零域 crate 依赖（UI/域隔离 D-C-03）。

## 2. 完成范围

| 文件 | 变更 |
| --- | --- |
| `hermitix-htpc/crates/hermitix-ui/src/learn.rs` | 新建（526 行）：镜像型/协议型/LearnPage 状态机/纯函数族/8 单测 |
| `hermitix-htpc/crates/hermitix-ui/src/lib.rs` | 注册 `pub mod learn;` |
| `hermitix-htpc/crates/hermitix-ui/src/pages.rs` | `LEARN_ID` 常量；PAGES 注册表插第 7 项；`nav_groups` 新增「学习」组；`domain_entries` 扩至 7；`domain_pages` 增 `learn` 形参入 match；总览快捷入口补学习卡；两纯数据对账单测改 9/7 |
| `hermitix-htpc/crates/hermitix-ui/src/shell.rs` | `UiShell::build` 壳层本地构建 LearnPage（None 桥）传入 `domain_pages`；装配日志；`UiShell.learn` 字段 |
| `hermitix-htpc/crates/hermitix-ui/src/app.rs` | 冒烟钩子：导航环补 LEARN_ID + 学习域页断言段（栈页可达/无桥显式未接线/inject_loaded 直渲/选中收敛）+ 终态 println 扩句 |
| `docs/质量保证/审计报告/机器校验.json` | check_docs 副产物：`total_docs` 77→79（新增本交接文档后） |

未触碰：`hermitix-learn` 域 crate、app 组装层 `PageContexts`/`run()` 签名、main.rs、服务端——RT-10 桥恒 None，接线归 RT-11。

## 3. 关键改动与决策

- **UI/域隔离（D-C-03 同款）**：learn.rs 不依赖 `hermitix-learn`；`DeckItem{id,name,card_count}`/`CardItem{id,deck_id,front,back,due_at,lapses}` 为域行类型镜像（同 LoginRequest 范式），转换归 RT-11 app 组装层。
- **异步桥 Option 范式（05 §9.3 同款通道）**：`LearnPageContext{on_request: Option<LearnRequestFn>}`；RT-10 shell 恒注入 None。`request()` 分发：有桥=执行器接管（tokio 任务 + `async_channel::bounded(8)` 回合主循环 `apply_event`），无桥=hint 显式「xx未发送：学习域桥未接线（RT-11 交付）」——禁假功能。
- **刷新按钮镜像 media.rs 工具行范式**：不吃页头动作区（`page_header` actions 传空），工具卡（`section("工具")`）内自建 `refresh_button: Button` 作 LearnPage 字段持存，wire/`activate_refresh`（`emit_clicked`）复用——修掉初版 `observe_children().find_map` 拿不到页头子树按钮的运行期 panic 缺陷（幽灵完成防范：未编译验证不落盘）。
- **两级呈现**：卡组清单（widget_name 绑卡组 id，选中行「▸」前缀）→ 卡片清单（`visible_cards` 按 deck_id 过滤；None=空态）。**UI 不本地判属主**：卡片可见集=服务端投影，属主隔离由 RT-7 双属主读口收口（T-LEARN-08），只如实呈现回传条目。
- **选中收敛规则**：`Loaded` 回填后 selected_deck「在场则留、否则落首个（服务端返回序）」——UI 与 app 两侧同源，冒烟用 `selected_deck()` 断言。
- **复习入口不预造**：SM-2 调度/复习会话域层已实现（M5-c），UI 入口随 RT-11 桥接线批交付；本页只呈现卡组/卡片，无占位假按钮。
- **纯函数族（禁硬编码业务数据）**：`validate_deck_name`（空白拒收）/`deck_line`（计数 None=「计数未同步」如实呈现）/`card_line`/`due_label`（None/空串=「无到期日」、有值=「待复习」）/`visible_cards`/`cards_count_line`/`request_label`/`event_label`——全部单测钉死。
- **冒烟钩子定位同登录页 `set_credentials`/媒体页 `inject_loaded`**：`inject_loaded`/`activate_refresh`/`activate_select_deck`/`selected_deck`/`hint_text` 为测试注入面，不承担生产数据通路（生产事件只从 `LearnEvent` 来）。

## 4. 验证方式及结果

| 门禁 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 净 |
| `cargo clippy --workspace --all-targets` | 0 warning 0 error（修掉 redundant_guards/useless_vec/dead_code 三处） |
| `cargo test --workspace` | 927 passed 0 failed（较 RT-8 基线 +8 learn 纯函数测试） |
| `cargo test -p hermitix-ui` | 73 passed（65+8） |
| xtask conflicts | PASS 11/11 违规 0 |
| xtask test | 927/0 退出码 0 |
| check_docs.py | PASS 扫描 78→79 文档 107 卡 违规 0 |
| audit_trace.py | PASS 107 卡 问题 0 |
| s15 契约门禁 | `cargo test -p hermitix-net s15` 2/2（learn=M0/files=M7 已注册，本次零改动复跑） |
| GUI 冒烟（重建二进制） | `cargo build -p hermitix-app --no-default-features --features media,vision,book,lobby` + `HERMITIX_UI_SMOKE=1 ./target/debug/hermitix-app.exe`：smoke-ok 全链通过，学习域页段（栈页可达/无桥显式未接线/inject_loaded 直渲 d1 默认选中/activate_select_deck("d2") 本地切换+无桥未接线反馈）取证 |

## 5. 已知限制或风险

- **桥未接线（RT-10 恒 None）**：刷新/选卡组在 UI 层只做本地呈现与显式未启用反馈；真实数据通路（decks/cards 读口、deck::get_card 按 id 读口）随 RT-11 LearnBridge 接线。
- **学习页无真实数据渲染取证**：冒烟只验状态机（inject 直渲），未接真实服务端/缓存端点级回归（属 W4+  rusqlite 重写与 RT-11 冒烟学习段范围）。
- **due_label 只判空串不解析时间**：「待复习」为保守文案，不展示距到期天数（RFC 细节随复习会话批）。

## 6. 未完成事项

- RT-11：learn app 桥接线（LearnBridge + UiMsg 回合 + RT-7 留观察项 `deck::get_card` 按 id 读口补可见性校验 + 冒烟学习段断言）。
- 冒烟钩子终裁（UiMsg 通道/APP_ID/smoke 钩子长期保留）为跨批次待裁项，本棒不触碰。

## 7. 后续接手所需上下文

- 新棒入口：`crates/hermitix-ui/src/learn.rs` 模块头契约口径（镜像/桥/两级呈现/冒烟钩子定位）；`LearnPageContext.on_request` 注入点即 RT-11 接线位（shell.rs `build()` 内 `learn_context` 构造处）。
- 服务端口径基线：learn 契约盘点 `docs/需求文档/领域细分/学习领域/契约盘点.md`；属主隔离口径 `docs/需求文档/领域细分/通用基础/服务端属主校验与隔离缺陷清单.md`（RT-7 修复记录）。
- 范式参照：media.rs（工具行/异步桥/冒烟钩子全套）、reader.rs（Option 桥 + 冒烟断言链 app.rs `run_reader_checks`）。
- 域侧既有资产：SM-2 调度（M5-c）、`list_cards_by_deck` 双属主过滤（RT-7/ae5fb90、T-LEARN-08）。