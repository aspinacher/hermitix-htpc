# 贡献指南

> 完整研发流程见仓库根 `研发流程/README.md`；本档只列 hermitix-htpc 客户端的特有约定。

## 分支与提交

- 分支：`main`（保护）/ `release/vX.Y.Z` / `hotfix/*`
- 提交信息：约定式提交（feat/fix/docs/refactor/test/chore + 域前缀），如 `fix(media): 4K硬解竞态`
- 每次提交前：`cargo fmt --all` + `cargo clippy --workspace -- -D warnings`

## 变更门禁（必须全绿）

1. `cargo check --workspace --features full`
2. `cargo test --workspace --features <涉及域>`
3. `cargo deny check`（无域间依赖/无高危advisory）
4. 涉及 Guard/流程/API 变更 → 同步更新对应文档 + 跑 `python docs/质量保证/工具/check_docs.py` 与 `audit_trace.py`（P1/P2 门必须 PASS）

## 新增功能点/域

- 新功能点：按 `docs/接入指南/域接入指南.md` 模板建详情卡 → 过共存审查清单（11-共存矩阵 §5）→ 补功能点→任务映射表
- 新域：完整 13 步接入清单（域接入指南 §1）

## 架构决策

- 影响模块边界/通信通道/资源策略的变更必须先写 ADR（docs/决策记录/），评审通过后实施

## 文档同步义务

改代码必须同步文档（防漂移）：接口变更→API契约；流程变更→业务流程详细规格；新组件→组件库规格。文档漂移会被 P1/P2 审计脚本抓住。
