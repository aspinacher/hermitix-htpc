# qa-03 验收清单与缺陷分级（PQ0~P5 可执行化 + NFR 实测表 + 缺陷四级 SLA）

> 作者：qa-engineer（凌无缺，fusion-refactor）· Phase 3 交付 3/3
> 输入：docs/质量保证/质量门禁.md（PQ0~P5 原文）、arch-06-nfr.md（七条硬指标+PQ 对齐）、pm-03-stories-metrics.md（D1/D2 升级门、北极星与过程指标）、arch-07-risks.md（风险登记册四列口径）、pm-02-mvp-scope.md（M0~M6 出口准则）、ops-01/02/03（CI/MSI/灰度）
> 人力假设：**单人 + AI agents**。每门固定双角色 = 执行人（自检） + AI 复核（模型扮演独立评审）；无「两人同时在场」依赖。

## 1. PQ0~P5 六门可执行验收清单

> 总通过标准沿用质量门禁.md §3：S1=0 且 S2≤5（均有处置记录）且 P5 签署。开发期 PQ1~PQ3 为代码门，PQ4/PQ5 为发布门；**每门检查项必须可测量，不可测量即不允许出现在清单**。

### PQ0 就绪（开工门）
- 准入：S0 骨架任务卡已拆出。
- 检查项：
  - [ ] `cargo check --workspace --features headless` 退出码 0（现状必然失败，crates 未全落地，pm-02 M0）
  - [ ] `python docs/质量保证/check_docs.py` 退出码 0（修 `check_docs.py` 对不存在路径 `研发流程/README.md`、`研发流程/评审模板/阶段门评审.md` 的引用失败的现状，pm-02 M0 出口）
  - [ ] `xtask conflicts` 空依赖图通过（域间 0 边断言可执行，arch-06 PQ0）
  - [ ] 152 篇 md 均 >150 字符且含实质章节；版本号/日期齐备（check_docs.py R-struct）
  - [ ] docs 基线 tag `docs-v1.1-frozen` 已打
- 准出：上 5 项全绿 + CI 首跑记录归档 `.task-memory/phase3/ci/pq0.md`。
- 责任人：自检=开发者；AI 复核=跑一遍命令贴退出码，不允许口头确认。

### PQ1 机器一致 + 共用层固化（契约/单元/集成绿）
- 准入：PQ0 绿；契约盘点清单已归档（pm-02 §5：`contracts/{media,lobby}-contract-baseline.txt` + 插件路由源码 + `备份/旧项目-20261127/hermitix-lobby/contracts/openapi.json`）。
- 检查项：
  - [ ] check_docs.py 0 违规且 R-id/R-count 收敛到 **15/23/22/16/16/15 与 48/44/15**（pm-03 §4 D1）
  - [ ] **R-api-server 规则已入脚本**：docs 端点 ↔ 服务端实测端点差异数=0（D1 新增强制规则，M4/M5 域交付时为 0）
  - [ ] audit_trace.py T1~T5 通过：每个 Must 功能点四向可追溯（流程/API/任务卡/验收用例）无空格
  - [ ] hermitix-net/cache/ui 单测行覆盖 **≥70%**、分支 ≥55%（cargo-llvm-cov lcov）
  - [ ] mockito 契约测试全绿：Host/Raw 双信封、401 单飞 `expect(1)`、四队列配额、429 Retry-After（qa-02 FM-BD-02/03/24/25）
  - [ ] hermitix-cache：CachePool::open/attach_domain/conn 全 API 面集成测试；LRU 配额边界与 presign 过期边界绿（FM-BD-22/23）
- 准出：上 7 项全绿 + lcov/契约报告归档 `.task-memory/phase3/ci/pq1.md`。
- 责任人：自检=开发者；AI 复核=独立重跑命令并核对数值。

### PQ2 单域对等（每域 tag + 冒烟清单）
- 准入：该域 task 卡全部关闭；qa-02 §3 该域用例全执行。
- 检查项：
  - [ ] 该域 tag 已打；对等冒烟清单 100% 通过（媒体库/播放/时间线/曲库/书库/游戏库 6 条各自 headless 冒烟）
  - [ ] critic 边界用例绿：域内每条 Must 故事配一正一反（qa-02 §1 ↔ §4 映射表无缺口）
  - [ ] critic 视觉走查：该域 39 页中属该域页面 × 五态 逐页打勾（fe-01 §5~§9 三态矩阵）
- 准出：该域可独立 tag 发布（features 隔离，arch-02 §2.2-11 保留）。
- 责任人：自检=开发者；AI 复核=按清单逐页核并记录缺失页号。

### PQ3 全域集成（集成 + 压力 + 降级）
- 准入：PQ2 全域绿；`cargo deny check` 0 域间依赖。
- 检查项：
  - [ ] critic 域切换 **100 次 0 死锁 0 崩溃**、单次 <500ms（P95）（arch-06；db-01 §0.1 证切换无 DB I/O）
  - [ ] critic 三实例并行 **30min 零串扰**：目录树快照一致、端口 47830+hash 三者互不相同、token 串号回归绿（qa-02 FM-BD-09/10/11）
  - [ ] critic 弱网场景（RTT 2s/丢包 30%）降级链绿：超时文案、局部重试、降码率不中断（FM-BD-01）
  - [ ] critic Guard 四类互斥各一例绿（GpuExclusive/AudioExclusive/Fullscreen/IoPriority，FM-BD-04~08），5s 宽限禁 panic
  - [ ] critic 家长控制：拦截 **100% 生效**、误拦截 **=0**（qa-02 FM-COM-12/FM-US-08，回归集固化）
  - [ ] critic mDNS 不可用降级（手动地址）与 mpv 缺失降级绿（FM-BD-13/16）
  - [ ] S1/S13/S14 三链走查双人（自检+AI 各自独立记录）差异 ≤2 处且均为措辞（pm-02 M2 出口）
- 准出：上 8 项全绿 + 压力测试报告归档 `.task-memory/phase3/ci/pq3.md`。
- 责任人：自检=开发者；AI 复核=独立走查并出差异清单。

### PQ4 发布就绪（构建/安装/更新/回滚）
- 准入：PQ3 绿；ops-02 MSI 流水线定义完成。
- 检查项：
  - [ ] critic 体积：minimal **<45MB**、standard **<60MB**、full **<70MB**（`ls -lh` 全矩阵记入产物元数据）
  - [ ] critic 冷启动 P95 **<3s**（minimal）/ **<3.5s**（standard），20 次取分布（xtask bench）
  - [ ] critic 首屏壳渲染 **<300ms** 与数据回灌分列记录（arch-06 待确认 #6 口径已确认；qa-01 §6-2）
  - [ ] critic MSI 安装/更新/回滚/卸载保留数据全流程绿（ops-02；ADR-008）
  - [ ] critic 发布检查清单全项打钩；P5 产品主人签发场景覆盖/P0 取舍/排除边界三项
- 准出：v0.2.0 standard 可发布。
- 责任人：自检=开发者；AI 复核=按清单逐项贴数值。

### PQ5 监控与自愈（上线后可观测）
- 准入：PQ4 绿；COM-08 崩溃上报链路部署。
- 检查项：
  - [ ] panic.log 含堆栈且**无敏感字段**（账号/token/路径不含用户目录名）——自动 grep 校验
  - [ ] app.log 5MB 轮转生效（media library.rs 模式），`shell.about` 可导出诊断报告
  - [ ] critic 崩溃率 <0.5%/周、续播误差 <5s、北极星（家庭周活跃场景数）≥5/家庭/周 的埋点口径已接入（匿名化事件表）
  - [ ] 灰度观测面板（ops-03）五指标有数据：崩溃/内存/CPU 空闲/切换 P95/续播误差
- 准出：可放量。
- 责任人：自检=开发者；AI 复核=抽 3 条日志与看板数据核对。

## 2. 升级门 D1 / D2 执行细则（pm-03 §4）

| 门 | 定义 | 这是哪类门 | 验收时的抽查动作 | 合格线 |
|---|---|---|---|---|
| D1 | P1 门必须包含「API 契约 ↔ 服务端实测端点」一致性规则（新增强制 R-api-server） | **文档门 + 代码门混合** | 跑 R-api-server 脚本 → 输出差异清单；随机抽 8 个域端点人工 diff 一遍 | 差异数=0；M4/M5 域交付时为 0，其余期趋势下降 |
| D2 | 每个 Must 功能点详情卡要达到「六字段 + 验收用例 + 数据/状态/错误码」可执行深度，Must 卡须补齐至 **≥1500 字符**或拆分为子卡 | **任务卡质量门禁（不是代码门禁）** | `find docs -name '*.md' -path '*功能点*' \| xargs wc -c \| sort -n` 输出 Must 集分位；抽 5 卡人读；AI 复核卡粒度 | Must 卡 min ≥1500 字符；抽 5 卡无空格字段；**AI 代理任务闭环率 ≥70%**（低于此回 pm-01 补卡，pm-03 §5） |

> 说明：D2 判的是「卡能不能让单个 AI 代理独立完成」，与代码是否跑通无关；但卡不合格 → PQ1 的 traceability 检查必挂，所以验收顺序必须是 **D1/D2 先于 PQ1**。

## 3. NFR 验收实测表（每项给测量方法与合格线）

| 指标 | 目标 | 测量方法 / 工具 | 合格线 | 记录位 |
|---|---|---|---|---|
| 冷启动（启动到可交互） | minimal <3s / standard <3.5s | main 入口 + 首帧可交互两点时间戳写入 app.log（vision/src/main.rs:49 log_app 模式统一走 tracing）；xtask bench 重复 20 次取 P95 | P95 <3s / <3.5s | `ci/pq4.md` |
| 首屏域初始化（壳） | <300ms | instrument init 耗时 tracing span；同步壳（<50ms）与「数据首帧」分两栏记录 | 壳 <300ms；数据回灌单列不计入 300ms 口径 | `ci/pq4.md` |
| 数据回灌 | 首帧含可用数据 | UiMsg 回灌完成时间戳 | 媒体库首帧有数据或明确空态（非永久 spinner） | 同上 |
| 域切换 | <500ms ×100 | xtask bench + INT-05 冒烟脚本；懒 ATTACH 后切换无 DB I/O（db-01 §0.1 不 DETACH） | P95 <500ms 且 100 次 0 死锁 0 崩溃 | `ci/pq3.md` |
| 内存常驻（4K） | <800MB | 压力期任务管理器采样 + CI 采样上报（W1 后） | 4K 播放 10min 稳态 <800MB | `ci/pq3.md` |
| CPU 空闲占用 | 不劣于旧客户端 | 5min 平均采样；BackgroundOrchestrator 30s 检查 + IoPriorityGuard::low() + TokenBucket | 空闲 CPU <2% 单核；前台帧时间方差 <10% | `ci/pq3.md` |
| 二进制体积 | minimal <45MB / standard <60MB / full <70MB | `cargo build --release` 后 `ls -lh` 全矩阵 | 三值全达（standard 60MB 为假设值需实测校准，pm-02 M3） | `ci/pq4.md` |
| weak-net 表现 | 降级不崩塌 | clumsy/WinDivert 施加 RTT 2s 丢包 30%（qa-02 FM-BD-01） | 无白屏、降码率不中断、错误文案明确、后台退避不打满 CPU | `ci/pq3.md` |
| 多 Profile 隔离 | 30min 零串扰 | 三实例并行 + 目录树快照比对 + 端口断言（FM-BD-09/10） | 快照一致、端口互不相同、token 串号=0 | `ci/pq3.md` |
| 家长控制命中 | 拦截 100% / 误拦截 0 | 集成测试 + 运行日志计数 | 拦截 100%、误拦截 0（回归集固化） | `ci/pq3.md` |
| 崩溃率 | <0.5%/周 | COM-08 上报 + panic.log 统计 | <0.5%，panic.log 必含堆栈 | `ci/pq5.md` |
| 续播精度 | <5s | 集成测试（双设备） | 误差 <5s；书籍 <1 页 | `ci/pq3.md` |
| 进程模型 | 自家进程唯一 | CI 冒烟期 dump 进程树 | 单进程；**mpv 播放子进程为豁免声明项，须写入验收模板**（arch-06 进程模型行） | `ci/pq3.md` |

## 4. 缺陷分级标准与 SLA

| 级别 | 定义 | 典型示例 | 修复 SLA（单人+AI） | 放行影响 |
|---|---|---|---|---|
| 致命 P0 | 主流程不可用、数据丢失、安全越权、崩溃循环、无法启动/安装 | 无法登录、db 损坏丢数据、越权看到 kid 过滤内容、Guard 死锁卡死 | **即时阻断**：当日修复或回滚，暂停发版 | No-Go |
| 严重 P1 | 主流程受阻但有 workaround；NFR 硬指标超标 >20%；错误码/文案误导用户 | 域切换 700ms（<2×预算）、发包漏文件、401 误登出 | 24h 内修复（单人场景：当日或次日） | 阻塞对应里程碑出口 |
| 一般 P2 | 非主流程功能缺陷、边界文案不当、偶现可复现规避 | 空态缺主操作、离线下载偶发不续传 | 随下一里程碑 | 不阻塞，必须进 backlog |
| 轻微 P3 | 视觉细节、非阻塞建议 | 间距 1px 偏差、动画曲线建议 | 登记 backlog | 不阻塞 |

- **UX 缺陷归级争议处理**：按「后果」定级而非「观感」——误导导致用户误操作（如删除无二次确认）按后果级定；纯观感最高只到「一般」。争议由执行人定级 + AI 复核仲裁，**AI 只复核证据不改级，改级必须在缺陷单写理由**。
- **缺陷报告模板**（登记到 `.task-memory/phase3/acceptance/defects.md`，追加式）：

```
[ID] DEF-<日期>-<序号>  [级别] 致命/严重/一般/轻微  [状态] 新开/修复中/已验/关闭
[环境] OS 版本 / 渠道 minimal-standard-full / 版本号 / Profile
[复现步骤] 1. ... 2. ... 3. ... （精确到页面名与操作）
[频率] 必现 / 偶现(N/20) / 一次性
[期望] 可判定的一句话
[实际] 同上
[证据] 截图路径 或 panic.log/app.log 摘录（脱敏）+ traceId
[关联] 对应用例编号（qa-02）与任务卡
```

## 5. 验收流程（单人 + AI agents 模式）

1. **任务卡级**：每张卡完成即跑自检清单（编译 / 单测 / 契约 / 该卡对应 qa-02 用例一正一反 / 文档同步）→ AI 复核跑命令贴退出码 → 才可关卡。作者不自评（质量门禁.md 原则）在本模式下由「AI 独立复核」承接。
2. **里程碑双闸**：pm-02 M0~M6 出口准则逐条 + 对应 PQ 门禁；双记录 = 自检记录 + AI 复核记录各一份。
3. **发布前全量走查**：qa-02 §2 的 11 条走查由「开发者自走」与「AI 独立走查」各产一份记录（fe-01 页名打勾），差异 ≤2 处且均为措辞才放行（P4 双人独立走查的单人等价）。
4. **里程碑 → 门禁 → 必过用例集映射**：

| 里程碑 | 必过门禁 | 必过用例集（qa-02） |
|---|---|---|
| M0 基建 | PQ0 | —（工作区可编译 + docs 基线） |
| M1 双域 | PQ1 + PQ2(media,vision) | FM-US-01/02/03/05/06；FM-WK-R1/R2/R6；FM-MED-01~08；FM-VIS-01~06；FM-BD-01/02/13/16 |
| M2 三域+COM | PQ2(lobby) + PQ3 | FM-US-07/08；FM-WK-R3/R8；FM-LOB-01~08；FM-COM-01~08/11/12；FM-BD-04/05/06/09/10/11/12 |
| M3 家庭闭环 + v0.2.0 | PQ3 全量 + PQ4 | FM-WK-R4/R5/R10.5；FM-COM-13/14/15；FM-VIS-06/07；FM-MED-09/10；FM-BD-14/15/18~21 |
| M4 音乐 beta | 契约基线 D1 + PQ2(music) | FM-US-09；FM-WK-R7；FM-MUS-01~06；FM-BD-26/27 |
| M5 书籍 beta | 契约基线 D1 + PQ2(book) | FM-US-10；FM-WK-R8(S8)；FM-BOO-01~08；FM-BD-28 |
| M6 P2 池 | 按项 | backlog 逐项转用例后进 PQ2 |

## 6. 验收记录落盘位置

统一落 `.task-memory/phase3/`（与 phase1/2 任务记忆同域、git 已跟踪，避免散落 docs）：
- `acceptance/M<n>-checklist.md`：每里程碑验收清单与勾选结果
- `acceptance/M<n>-self.md` / `acceptance/M<n>-ai.md`：双角色独立走查记录；`acceptance/defects.md`：缺陷登记册（追加式，按 §4 模板）
- `ci/pq1.md ~ ci/pq5.md`：CI 门禁报告（ops-01 上传 lcov/契约/基准数值）
- 命名：`YYYY-MM-DD-<门>-<PASS/FAIL>.md`；发布前全量走查汇总为 `acceptance/release-<version>.md`（对应 P5 签发附件）。
