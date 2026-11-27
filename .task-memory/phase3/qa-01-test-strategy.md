# qa-01 测试策略与分层（hermitix-htpc 统一客户端）

> 作者：qa-engineer（凌无缺，测试验收工程师，fusion-refactor）· Phase 3 交付 1/3
> 输入：.task-memory/phase1/pm-01-feature-screening.md、pm-03-stories-metrics.md、arch-02-target-arch.md、arch-06-nfr.md；.task-memory/phase2/be-01-net-stack.md、db-01-model.md、fe-01-ia-pages.md；docs/质量保证/质量门禁.md
> 现实约束：**单人 + AI agents**。QA 设计第一原则＝一次配置、长期自动执行、失败即阻断；任何需要「两个人同时在场」的门禁都给出单人等价替代方案。

## 0. 结论速览

1. 六层金字塔：**单元 60% / 集成 20% / 契约 10% / E2E 5% / 视觉回归 3% / 冒烟 2%**（按维护成本占比，非用例条数）。
2. 硬门禁数字：core/net/cache/ui 行覆盖 **≥70%**、分支 ≥55%；域逻辑层 **≥60%**；net+cache+core 集成场景 **100% 执行**；冷启动 **<3s**、域切换 **<500ms/×100**、体积 full <70MB/minimal <45MB（arch-06 §1.3 + 测试分层行）。
3. UI 表现层（hermitix-ui 与各域 ui 段）**不追行覆盖率**，以「headless 编译 + 39 页导航冒烟 + widget 树结构快照」替代——理由见 §5.2。
4. flaky 处置：CI 内重试上限 **2 次**，超限标记 `#[flaky]` 移入 nightly job；连续 3 次 nightly 失败即升级为阻断或修复，不允许长期挂网。

## 1. 测试金字塔与各层职责

| 层级 | 范围 | 责任方 | 自动化目标 |
|---|---|---|---|
| 单元 | 域逻辑层纯函数（types/api 映射/viewer/slideshow/caption_sync/lobby 冲突解析）+ core（Config/Profile/Guard/错误映射/i18n 表）+ cache（LRU/quota/presign 过期判定/migration 版本推进） | 实现该 crate 的 AI 代理起草 + 开发者复核 | 核心 crate 行覆盖 ≥70%，全部进 CI `test-unit`，零网络零 DB 文件（内存 SQLite） |
| 集成 | net+cache+core 组合：CachePool::open/attach_domain/conn（db-01 §3.2 全 API 面）、ApiClient 双信封+401+限流真实走 HTTP mock、TokenStore 原子落盘、DownloadEngine 分片与 sha256、并发三 Profile 交叉断言（arch-06 多 Profile 行） | 开发者 + qa-engineer 设计用例 | 100% 场景执行不降级（arch-06），每用例独立 tmpdir Profile |
| 契约 | mockito 对服务端实测契约：Host/Raw 双信封逐端点（be-01 §3.2）、401 单飞序列、四队列限流配额、traceId 透传、错误码→HermitErrorKind 映射表 12 行逐行（be-01 §3.4） | qa-engineer 主导，be-01/be-04 提供基线 | PQ1 门禁项；契约基线（contracts/*baseline）变更加 1 条 mock 断言 |
| E2E | headless 模式全流程：bootstrap_headless(Profile)→登录(mock)→shell.home→Alt+1..5 切域→播放 stub→退出 | qa-engineer + app 维护者 | 33 页（M2 范围）导航断言 100% 通过；5 条主链（见 qa-02 §4） |
| 视觉回归 | widget 树结构快照（JSON）+ 39 页×五态基线；像素级截图仅开发者本机跑 | 前端 + qa-engineer | 结构 diff=0 才能合入；像素 diff <0.1% 且无 widget 增删 |
| 冒烟 | headless 编译 + 启动 + 路由表注册断言 + 防抖切换断言 + 无 panic.log（fe-04 方法论） | devops CI | 每次 push 全量跑，target <3 min |

### 1.1 单元层细则
- 域 crate 的纯函数边界：`types/api`（DTO 映射）、`viewer`（缩放矩阵/适配）、`slideshow/caption_sync`（pm-03 §6 定为确定性代码）、lobby `conflicts`（核心缺失判定）——这些是允许单测的部分；`ui` 段一律不写单测。
- Guard 单测（arch-02 §2.3）：try_acquire 非阻塞、500ms 轮询、广播降级（4K 软解/共享音频）、Drop 释放、100 次抢占零死锁——**禁止**在单测里断言 panic 行为（5s 超时 panic 已被 arch-02 §2.2-7 否决）。

### 1.2 集成层细则
- 组合边界写死：任何集成用例必须是 net+cache+core 三者至少其二 + 真实 HTTP mock + 真实 tmpdir DB；纯 net 用例归契约层，纯 cache 用例归单元层。
- 断言落盘 artifacts：manifest、路径树、schema 差异。

### 1.3 E2E 层细则
- headless 入口沿袭 be-01 §3.6：`NetStack::new_headless(profile)`，与 GUI 共用契约/信封/错误映射/TokenStore/DownloadEngine 100%。
- E2E 不依赖真实服务端：base_url 指向 mockito；发现走「HERMIT_SERVER 环境变量 / 手动地址」分支（media cli.rs:49-68 范式），mDNS 在 CI 不可用是既定事实。

## 2. 工具选型

| 用途 | 选型 | 说明 |
|---|---|---|
| 单测/集成/E2E | `cargo test`（workspace，`--features full`） | 与 cargo-nextest 兼容，为 CI 并行与 retry 预留 |
| 性能基准 | `criterion`（xtask bench 或 crates/app/benches/） | 冷启动 + 域切换两基准，硬断言阈值内嵌（见下） |
| HTTP mock | `mockito` 1.x（async server） | PQ1 已定（arch-06），锁 reqwest 0.12 兼容 |
| DB/Profile 隔离 | `tempfile`（dev-dependency） | 每用例 `tempdir()` + `ProfileResolver` 指向该目录 |
| 结构快照 | `insta`（widget 树 JSON 序列化） | GTK4 widget 树可遍历（gtk::prelude::WidgetExt 递归）→ serde_json → insta 快照 |
| 覆盖率 | `cargo-llvm-cov`（lcov 输出）+ lcov 过滤器排除 ui 段 | 替代 llvm-cov 的原生 html，CI 上传 lcov |
| 静态门 | `cargo clippy -- -D warnings`、`xtask conflicts`、`cargo deny`（外部依赖） | 域零依赖不能只靠 deny（arch-06 域隔离行已声明），conflicts 是权威 |

### 2.1 criterion 基准骨架（硬门禁内嵌）

```rust
// xtask/src/bench.rs（或 crates/app/benches/bench.rs）
use criterion::{criterion_group, Criterion};
use std::time::{Duration, Instant};

fn gate<T>(name: &str, budget: Duration, f: impl Fn() -> T) {
    let t0 = Instant::now();
    let out = f();
    let el = t0.elapsed();
    assert!(el < budget, "NFR gate failed: {name} took {el:?}, budget {budget:?}");
    out
}

fn bench_cold_start(c: &mut Criterion) {
    c.bench_function("cold_start_headless", |b| {
        b.iter(|| {
            let tmp = tempfile::tempdir().unwrap();
            gate("cold_start", Duration::from_secs(3), || bootstrap_headless(tmp.path()))
        })
    });
}

// 域切换：100 次取 P95，arch-06 NFR 行「压力 100 次零死锁零崩溃」
fn bench_domain_switch(c: &mut Criterion) {
    c.bench_function("domain_switch_p95", |b| {
        b.iter_custom(|iters| {
            let mut samples = Measure::new();
            for _ in 0..iters.min(100) { /* media.library → vision.timeline → … ×100 */ }
            samples
        })
    });
}
criterion_group!(benches, bench_cold_start, bench_domain_switch);
```

- 阈值即门禁：cold_start <3s（minimal）/ <3.5s（standard）；domain_switch P95 <500ms 且 100 次 0 panic。CI bench job 超阈即红，不允许「记录后放行」。

### 2.2 mockito 契约骨架（401 单飞，PQ1 素材）

```rust
// crates/hermitix-net/tests/contract_host_envelope.rs
#[tokio::test]
async fn host_envelope_and_401_single_flight() {
    let mut srv = mockito::Server::new_async().await;
    let refresh = srv.mock("POST", "/api/auth/refresh")
        .with_status(200).with_body(r#"{"code":"ok","data":{"accessToken":"fresh","refreshToken":"r2"}}"#)
        .expect(1)                      // 单飞铁律：并发 20 个 401 只发 1 次 refresh
        .create_async().await;
    let list = srv.mock("GET", "/api/vision/photos")
        .match_header("authorization", "Bearer fresh")
        .with_status(200)
        .with_body(r#"{"code":"ok","data":[],"message":null,"traceId":"t-1"}"#)
        .create_async().await;
    // 放置 20 个并发请求，全部持 stale token → 断言 refresh 调用次数=1、全部请求最终成功、无 LogoutRequired
}
```

- 配套断言：Raw 模式（media）平铺实体解析（be-01 §3.2）、`?token=` 查询鉴权、traceId 进 tracing 字段不上抛、429 读 Retry-After。

### 2.3 Windows / headless 环境说明
- GTK4 进程 init 是启动耗时主项（arch-06 待确认 #5）：所有 E2E/冒烟必须走 headless 特性（`--features headless`），**CI 不起 GTK**；GUI 行为靠人工走查 + 本机视觉回归补。
- 无头环境是纯 Rust：`bootstrap_headless(Profile) -> AppServices`（be-01 §3.6），可在 `cargo test` 内直接构造，无需 X/Wayland/GSettings。

## 3. 测试数据与隔离

| 项 | 策略 |
|---|---|
| Profile 隔离 | 每测试 `tempfile::tempdir()`，经 `ProfileResolver::resolve(dir)` 写入；断言 `profiles/<name>/{config.toml,tokens.json,db/,cache/}` 树；三 Profile 并行用例交叉断言互不影响（arch-06 多 Profile 行） |
| 端口 | 单实例锁端口 47830+hash(profile)%1000：单测固定三 fixture profile 名算期望端口，断言公式实现；集成用例用 high port range（如 47830+900）避让真实实例 |
| 种子 DB | 源＝服务端迁移脚本 `hermitix-htpc-server/plugins/*/db/migration/V1__*.sql`（lobby 域亦可对照 备份/旧项目-20261127/hermitix-lobby/crates/hermit-db/migrations/sqlite/0001..0006）；做法：把 SQL 灌入 tmpdir 的 `<domain>.db` 作为 fixture，客户端 migration 单测反向断言「跑同一 SQL 后 user_version 与必备表/列一致」（db-01 §5 迁移规则） |
| Token fixture | tokens.json 0600 + access/refresh 两态 fixture（valid / 5s 内过期 / 已轮换失效三组）；**不造明文 token 常量以外的假数据**，refresh 轮换后旧 token 失效场景必须有专用 fixture |
| 时钟注入 | core 提供 `Clock` trait + `now()` 注入点；预刷新窗口（TTL-margin）边界测试注入 now=expire-59s/-61s 两个边界值。**be-02 §7 风险（时钟不准→预刷新误判）由本注入点闭环，缺注入点即该用例判 P1 缺陷** |
| 时间戳格式 | 单条 ISO-8601 UTC 毫秒（`2026-11-18T00:00:00.000Z`，db-01 §2），给错误格式 fixture 断言迁移器拒绝 |
| mDNS | CI 不可用且不可注入 → 单测只测 discovery 纯函数（服务类型常量 `_hermitix._tcp.local.`，arch-08 §8.3），端到端发现走 TCP 兜底 + 手动地址断言 |
| 截图基线 | 基线图/快照存 `tests/fixtures/snapshots/`，版本化；重建基线须走 PR review，不允许本地静默 accept |

## 4. CI 门禁映射

| CI job | 跑的层 | 内容 | 失败规则 |
|---|---|---|---|
| check-conflicts | 结构门 | `xtask conflicts` 六条断言（域间 0 边/域只依赖 core+net+cache+ui+settings/共用层只依赖 core/core 无 path 依赖/app 行数/grep 门禁：net-cache-core 出现 `use gtk`、域 crate 出现 `reqwest`/`mdns_sd` 即失败） | 阻断（PR 不可合） |
| clippy | 静态 | `cargo clippy --all-targets -- -D warnings` | 阻断 |
| headless-check | 编译 | 渠道矩阵（minimal/stable/beta/nightly/headless）× cargo check + 体积记录 | 阻断 |
| test-unit | 单元 | cargo test 单元套件 + llvm-cov 覆盖率门槛 | 阻断（覆盖不足同红） |
| test-integration | 集成 | mockito+tempfile 集成套件 | 阻断 |
| test-contract | 契约 | 双信封/401 单飞/限流配额/错误码映射 | 阻断 |
| bench | 基准 | criterion 冷启动 + 域切换 + 体积矩阵 | 超阈即阻断（§2.1 硬断言） |
| smoke | 冒烟 | headless 启动 + 33 页路由注册 + Alt+1..5 切换 + panic.log 为空 | 阻断 |
| visual-regression | 视觉 | insta widget 树快照 39 页×五态 | 结构 diff≠0 阻断 |
| nightly | 全部 | flaky 套件 + 全矩阵 + nextest retry=2 | 失败仅告警 ticket，不阻断主干 |

- **与 ops-01（并行编写）的对接点**：流水线顺序固定为 **clippy → conflicts → headless check → test → 视觉回归**（成本从低到高，fail fast）；ops-01 负责 job 编排/缓存/产物上传（bench 数值、lcov、manifest），qa-01 定义每 job 的通过判据。冒烟与 visual-regression 的 runner 标签需 Windows（GTK/MSI），由 ops-01 配 self-hosted runner。
- **flaky 处置**：nextest retry=2 且均失败才算红；命中重试的用例自动打 `flaky` 标签进 nightly；nightly 连续 3 次失败 → 提 S1/S2 缺陷单强制修复或删除，禁止「已知 flaky」长期豁免。

## 5. 覆盖率口径

| 口径 | 目标 | 工具/判据 |
|---|---|---|
| core/net/cache 行覆盖 | **≥70%** | cargo-llvm-cov lcov，CI test-unit 硬门槛 |
| core/net/cache 分支覆盖 | **≥55%** | 同上（分支数据 nextest 汇总） |
| hermitix-ui | **不设行覆盖门槛** | §5.2 |
| 域逻辑层（types/api/viewer/slideshow/conflicts） | **≥60%** | 同上 |
| 域 ui 段 | **不测行覆盖** | headless 编译 + 导航冒烟 + 结构快照 |
| 集成场景执行率 | **100%** | arch-06「集成测试 100% 不降低」 |

### 5.2 UI crate 为何不追行覆盖率
事件驱动 GTK 代码的行覆盖需要真实事件循环与渲染，persona 人手下为覆盖而写的测试 ROI 为负且极易 flaky；改用三条可执行的等价证据链：①headless 编译（含链接期）保证代码可装配；②导航冒烟断言每页路由注册/切换/无 panic；③widget 树结构快照保证页面结构与五态组件不退化。覆盖率数字若用于汇报，UI crate 单独标注 N/A 而非 0。

## 6. 风险与待确认

| # | 风险/待确认 | 影响 | 处置 |
|---|---|---|---|
| 1 | GTK4 进程 init 精确耗时未实测（arch-06 待确认 #5） | 冷启动 3s 预算可能被吃穿 | W0 用 bench 首跑取数；超阈 → minimal 渠道/延迟域预加载 |
| 2 | media 冷缓存无本地 items（arch-06 待确认 #6；db-01 §8 T1） | 首屏 300ms 口径是「壳」而非数据，E2E 断言需区分 | qa-02 E2E 用例拆「壳 <300ms」与「数据回灌」两断言 |
| 3 | 媒体键/手柄输入桥未定（fe-01 §11.2 待确认） | E2E 无法自动化投递 VK_MEDIA_* | E2E 用 F5/F11/空格等效键兜底；真机走查补 |
| 4 | 像素级视觉回归在 Windows CI 上渲染不确定性（llvmpipe vs 真 GPU） | visual-regression 可能 flaky | 像素回归降级为本机门禁（提交说明附截图），CI 只跑结构快照 |
| 5 | DomainLimiter 四队列配额口径待确认（be-01 §3.7） | 契约层限流断言期望值未定 | be-01 与 qa 对齐一次配额表后写入 tests/contract/limiter.rs 常量 |
