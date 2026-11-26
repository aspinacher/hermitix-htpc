# ADR-007: 渠道差异用功能可见性开关而非分叉二进制

**状态**：已接受 ｜ **日期**：2026-11-24

**背景**：stable=full（五域编译）与 W3 仅排 music/book 骨架存在矛盾；按渠道分叉 Features 会产生两套二进制、两倍测试面。

**决策**：四渠道（minimal 除外）均编译 full；music/book 等未成熟域由 config.experiments.*_enabled 可见性开关控制（beta 默认开、stable 首版默认关）。功能转正 = 翻开关 + 发布说明。

**理由**：单一二进制消除渠道测试面翻倍；开关粒度到域，复用 Feature Flag 基建。

**后果**：设置页新增实验性功能区块（COM-03 Section）；P2 审计 T3 规则调整为 MUS/BOO 域允许骨架软覆盖 + beta 迭代跟踪清单。


---
