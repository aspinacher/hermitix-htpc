# ops-01 开发环境与 CI 管线（devops-engineer / Phase 3）

> 输入依据：arch-02 §2.2/§2.4、arch-04 §4.1、arch-05 §5.3、arch-06（七条硬指标+门禁）、pm-02、hermitix-htpc/CONTRIBUTING.md、docs/开发指南/环境搭建.md、docs/发布流程/发布流程.md §2。
> 人力假设贯穿全文：单人 + AI agents，无专职运维/CI 工程师——一切自动化优先、命令可复制。

## 0. 现状取证（动笔前实测，勿凭记忆）

| 项 | 实测结果 | 证据路径 |
|---|---|---|
| .github/ | 已有 ci.yml + release.yml，但均为骨架：ci.yml 的 GTK 安装步是 `echo` 占位、矩阵无 headless/xtask conflicts；release.yml 调用尚不存在的 `cargo xtask build/sign/package/update-manifest` | hermitix-htpc/.github/workflows/{ci.yml,release.yml} |
| crates/ app/ | **均不存在**，仅 Cargo.toml members 声明（M0 待建，`cargo check --workspace` 现状必失败） | hermitix-htpc/Cargo.toml `members=[10 crates + app]` |
| xtask/ | 不存在，但 Cargo.toml 已预留 `exclude = ["xtask"]` | 同上 |
| scripts/ dist/ | 不存在；根仓库 scripts/*.ps1 处于「已删除未提交」状态 | `git status --short`：` D scripts/register-sync-task.ps1`、` D scripts/sync-gitee.ps1` |
| 远端 | 仅 `gitee`（gitee.com/aspinacher/hermitix-htpc.git），而 Cargo.toml `repository` 写 github.com/hermitix/htpc——GitHub Actions 现无触发源 | `git remote -v`；README.md「远程」节 |
| .gitignore | 根仓库规则 `**/Cargo.lock` 与 `**/.cargo/` 对本客户端生效——红线冲突，见 §3.3 | D:/workspace/hermitix-htpc/.gitignore:31-32 |

## 1. 本地开发环境

### 1.1 工具链裁决表

| 项 | 裁决 | 理由（含取证） |
|---|---|---|
| Rust | stable（rustup，1.78+），禁用 nightly | 环境搭建.md §1 已定 1.78+；xtask/CI 全部门禁无 nightly 特性需求，引入 nightly 只会让 AI agents 多一条 drift 来源 |
| 目标 triple | `x86_64-pc-windows-gnu` 唯一 | 备份/旧项目-20261127/hermitix-lobby/scripts/package-windows.ps1 实证使用 `stable-x86_64-pc-windows-gnu` + `D:/tools/msys64/ucrt64/bin`；不为 msvc 建第二套工具链（单人不可维护） |
| GTK 运行时 | **MSYS2 UCRT64 预编译包**（否决 gvsbuild） | gvsbuild 需 MSVC Build Tools + 数小时从源码编译 GTK/GStreamer，单人维护两套 GTK 来源必漂移；lobby 既有打包脚本直接复制 ucrt64 DLL 清单，沿用同源最省 |
| gtk4 crate 版本 | 0.11 + `v4_12` feature（编译期版本下限 GTK 4.12） | hermitix-htpc/Cargo.toml workspace.dependencies 已锁；MSYS2 `mingw-w64-ucrt-x86_64-gtk4` 当前 ≥4.12 满足 |
| rusqlite | 0.29 **bundled**，禁依赖系统 sqlite3 | arch-05 §5.1：bundled 消除系统 SQLite 分发，利好单人打包 |
| mpv | winget `shinchiro.mpv`（0.36+） | 环境搭建.md §1；player.rs 进程外挂方案（见 ops-02 §4.3） |
| 工具链固化 | 提交 `hermitix-htpc/rust-toolchain.toml`：`channel="stable"` + `components=["clippy","rustfmt"]` | 防 CI/本机/AI agents 三者产物 drift |

### 1.2 MSYS2 包清单（对 docs/开发指南/环境搭建.md §2 扩写）

```bash
# UCRT64 Shell；$env:MSYS2_ROOT 本机为 D:/tools/msys64（文档写 C:/msys64，一律用变量引用勿写死）
pacman -S mingw-w64-ucrt-x86_64-gtk4 mingw-w64-ucrt-x86_64-libadwaita \
          mingw-w64-ucrt-x86_64-glib2 mingw-w64-ucrt-x86_64-pkgconf \
          mingw-w64-ucrt-x86_64-gcc base-devel \
          mingw-w64-ucrt-x86_64-adwaita-icon-theme \
          mingw-w64-ucrt-x86_64-gsettings-desktop-schemas
```

- **环境变量（系统级，VS Code 与 cargo 都要）**：PATH 前部 `%MSYS2_ROOT%\ucrt64\bin`；兜底 `PKG_CONFIG_PATH=%MSYS2_ROOT%\ucrt64\lib\pkgconfig`。
- **补正环境搭建.md 的遗漏**：adwaita-icon-theme（libadwaita 图标渲染必需）与 gsettings-desktop-schemas（GTK4 应用读取 gsettings 必需）原文档未列，不装则运行期图标空白/主题读取失败。
- **gtk4 crate 在 Windows 的硬要求**：① UCRT64 gcc + pkgconf 供 `gtk4.pc` 给构建脚本；② GNU 运行时 4 DLL（libgcc_s_seh-1/libstdc++-6/libwinpthread-1/libintl-8）随产物分发（清单见 ops-02 §3）；③ `#![cfg_attr(not(debug_assertions), windows_subsystem="windows")]` 已由 vision 实证（备份/旧项目-20261127/hermitix-vision/client/desktop/pc-windows/src/main.rs:1）——统一客户端 app/main.rs 沿用。

### 1.3 新成员 30 分钟搭环境清单

| # | 步骤 | 命令/动作 | 预计 |
|---|---|---|---|
| 1 | 装 rustup，default stable-gnu | `rustup default stable-x86_64-pc-windows-gnu` | 3 min |
| 2 | 装 MSYS2 到 `%MSYS2_ROOT%`，pacman -S §1.2 清单 | UCRT64 Shell | 8 min |
| 3 | 设 PATH/PKG_CONFIG_PATH，重开终端，验证 | `pkg-config --modversion gtk4` 输出 ≥4.12 | 2 min |
| 4 | clone（含子目录 hermitix-htpc/），headless 冒烟 | `cargo check -p hermitix-app --no-default-features --features headless` | 5 min |
| 5 | 跑应用 | `RUST_LOG=debug cargo run -p hermitix-app -- --profile dev` | 10 min |
| 6 | 提交前自查 | `cargo xtask fmt-check && cargo xtask conflicts`（§4） | 2 min |

## 2. workspace 工程规范

### 2.1 锁定依赖清单（实测 hermitix-htpc/Cargo.toml，M0 全量落地）

| 依赖 | 版本 | features | 消费 crate |
|---|---|---|---|
| gtk4 | 0.11 | v4_12 | app/ui + 5 域（禁止进 core/net/cache，§4 R6） |
| libadwaita | 0.7 | v1_5 | ui（仅系统明暗/设置窗）+ lobby |
| reqwest | 0.12 | json, rustls-tls, blocking | **仅 net**（域禁直连，§4 B1） |
| mdns-sd | 3.0 | — | **仅 net**（§4 B1） |
| tokio | 1 | full, rt-multi-thread, macros | app/core/net/cache/lobby actor |
| rusqlite / r2d2 / r2d2_sqlite | 0.29(bundled) / 0.8 / 0.23 | bundled | **仅 cache** |
| qrencode | 0.14 | — | net（pair 二维码） |
| tracing / tracing-subscriber | 0.1 / 0.3 | std / env-filter, fmt | 全 crate（规范见 ops-03 §4） |
| serde / serde_json / toml | 1 / 1 / 0.8 | derive — | core 配置、net 信封 |
| clap | 4.5 | derive, env | app（--profile/HERMIT_PROFILE） |
| notify / parking_lot / once_cell / dirs / chrono / uuid / url / futures / async-channel / thiserror / anyhow | 6.1 / 0.12 / 1.19 / 5.0 / 0.4 / 1 / 2.5 / 0.3 / 2 / 1 / 1 | — | core/config、ui 消息通道等 |
| gdk-pixbuf / gio / glib | 0.20 | — | ui/cache 缩略图 |
| gstreamer | **禁用** | — | mpv 进程外挂（arch-06 豁免），不链 GStreamer |

### 2.2 members 管理

- 现 11 成员（10 crate + app）+ `exclude=["xtask"]`（§4）。新增 crate 五步准入：① arch ADR 立项 → ② 写入 Cargo.toml members 与 workspace.package → ③ `cargo xtask conflicts` 空图通过 → ④ CI 矩阵加项 → ⑤ 文档树更新。
- **域间零依赖不是口号，是断言**：新 crate 未过 conflicts 不许合入 main（arch-02 §2.1「cargo metadata 断言强制」）。

### 2.3 三条工程纪律（含对 .gitignore 的修正）

1. **async-std 删除裁决**：workspace.dependencies 仍锁 `async-std 1.13(tokio1)`，但 arch-05 §5.3 明定其为「净删除项」（换 mdns-sd 后无消费方），Cargo.toml 是遗留占位。裁决：M0 从 workspace.dependencies 删行；`cargo xtask conflicts` 增加 B3 断言（任何成员 Cargo.toml 出现 `async-std` 即失败）；同时复查 trio 旧客户端 `mdns`/`sqlx` 不得进本 workspace。
2. **Cargo.lock 入库**：`**/Cargo.lock` 对库项目合理、对**二进制 app 有害**（MSI 不可重复构建、供应链不可追溯）。修正：.gitignore 增加 `!hermitix-htpc/Cargo.lock` 与 `!hermitix-htpc/xtask/Cargo.lock`，M0 提交 lock。
3. **.cargo/ 解禁**：`**/.cargo/` 会吞掉 `hermitix-htpc/.cargo/config.toml`（target-dir/rustflags 固化需要）。修正：增加 `!hermitix-htpc/.cargo/`。

## 3. CI 管线（基于现状 .github/workflows/ci.yml 扩写）

### 3.0 前置裁决：GitHub 镜像仓

远端只有 gitee，Actions 不会触发。裁决：增加 `origin=https://github.com/aspinacher/hermitix-htpc.git` 镜像，日常双推（gitee 保持 primary、GitHub 跑 CI）；同步脚本由运维线复建（`scripts/sync-gitee.ps1` 现处已删除未提交，恢复时追加 `git push origin main && git push origin --tags`）。**这是 ops-01 唯一阻塞项**，不落地则 §3.2 全部空转。

### 3.1 触发条件

| 事件 | 跑什么 |
|---|---|
| push main / release/* 、PR→main | quality → conflicts → headless → test 矩阵 → visual（占位） |
| push tag `v*` | release.yml（build/sign/package/update-manifest，见 ops-02 §6） |
| schedule 每日 04:00 | bench 基线（发布流程 §2.3） |
| workflow_dispatch | 任意渠道手动 |

### 3.2 Job 矩阵（stable 单toolchain，不设 nightly job）

| Job | Runner | 核心命令 | 质量门禁 | 失败处置 | 预算 |
|---|---|---|---|---|---|
| quality | windows-latest | `cargo fmt --all -- --check`；`cargo clippy --workspace --all-features -- -D warnings`；`cargo deny check`（外部 license/security）；`cargo clippy --manifest-path xtask/Cargo.toml -- -D warnings` | 零 warning / 零高危 advisory | 阻断 merge | ~10 min |
| conflicts | windows-latest | `cargo xtask conflicts`（§4） | R1~R6+B1~B3 全过 | 阻断 merge | ~1 min |
| headless | ubuntu-latest | `cargo xtask check-headless`（= `cargo check --workspace --no-default-features --features headless`） | 编译零错（R6 无 GTK 依赖核心层） | 阻断 merge | ~4 min |
| test | windows-latest ×{media,vision,lobby,full} + ubuntu ×{minimal,standard,headless, nightly-features} | `cargo xtask test --features <f>`（= `cargo test --workspace --features <f> -- --test-threads=1`） | 集成测试 100% 通过（arch-06 §测试分层） | 阻断 merge | ~8 min/矩阵项 |
| visual | windows-latest | 占位：`cargo xtask screenshot --golden`（与 QA 线对接，fe-01 页面 IA + fe-02 组件规范作基线） | 差异图 ≤2 处且需人工签认 | 不阻断（pilot 后转阻断） | ~6 min |
| bench | windows-latest | `cargo xtask bench --features full --baseline main`（每日） | 冷启动/域切换无回归 >10% | 通知，不阻断 | ~10 min |

### 3.3 缓存策略

- `Swatinem/rust-cache@v2`（cargo registry + `hermitix-htpc/target`，key 含 Cargo.lock 哈希）。
- MSYS2 运行时：`msys2/setup-msys2@v2`（`msystem: UCRT64`、`install:` §1.2 清单、`path-type: inherit`），并用 pacman 包缓存目录 `$MSYS2_ROOT/var/cache/pacman/pkg` 做 actions/cache 二级缓存——GTK 运行时是 Windows job 最大不确定项，必须缓存。
- **GTK 版本漂移防线**：quality job 额外输出 `pkg-config --modversion gtk4` 与 lock 记录，跨版本变更需人工确认（防止 MSYS2 滚动升级引入无声回归）。

### 3.4 门禁红线与时长预算

- 任一 job 红 = PR 不可 merge（main 分支保护勾选 Required checks：quality/conflicts/headless/test）。
- PR 全绿墙钟时长预算 **≤25 min**（矩阵并行）；超时即视为门禁设计失效，先拆 job 再加 runner，不许放宽门禁。
- **nightly 渠道豁免**：编译通过 + 单测即发（pm-02 §1 提示 + 发布流程 §1.2），test 矩阵降级为 full 单项。

## 4. xtask 工具链（架构师已裁决的依赖/卫生检查入口）

### 4.1 引入方式

- `xtask/` 为**独立小 workspace**（Cargo.toml `exclude=["xtask"]` 已预留）：自己的 `[workspace]` 空表，依赖 `clap 4.5 / serde 1 / serde_json 1 / toml 0.8`（不放 workspace.dependencies，避免污染统一；clippy 需按 §3.2 单独 lint）。
- 入口 `xtask/src/main.rs`（clap derive）；实现通过 `std::process::Command::new("cargo").args(["metadata","--format-version","1"])` 在 workspace 根取依赖图，serde_json 解析 `packages[].name/manifest_path/dependencies[].name` + `resolve.nodes[].dependencies`。

### 4.2 子命令表

| 命令 | 作用 | 对应门禁 |
|---|---|---|
| `cargo xtask conflicts` | 依赖图断言 R1~R6 + 禁令 B1~B3 | arch-06 §域隔离、PQ0 |
| `cargo xtask check-headless` | headless 全 crate 编译门禁 | arch-06 |
| `cargo xtask test --features <f>` | 统一测试入口（--test-threads=1） | CONTRIBUTING.md 变更门禁 2 |
| `cargo xtask fmt-check` / `cargo xtask clippy` | 提交前自查 | CONTRIBUTING.md |
| `cargo xtask size-gate --channel <c>` | MSI 产物体积门禁（ops-02 §5） | arch-06 二进制体积 |
| `cargo xtask doctor` | 本机环境体检：toolchain/组件/GTK 版本/mpv/PATH | 新成员 30 分钟清单第 4 步 |
| `cargo xtask build/sign/package/update-manifest` | 发布链（ops-02 §6，release.yml 已引用） | 发布流程 §3.1 |
| `cargo xtask bench` | 基准（发布流程 §3.1） | arch-06 性能项 |

### 4.3 conflicts 规则表（M0 首个交付物，先建门禁再搬代码）

| 规则 | 断言内容 | 实现要点 |
|---|---|---|
| R1 | 5 个域 crate 之间依赖边 = 0（cargo metadata 图，非 grep） | resolve 节点交叉比对 |
| R2 | 域 crate 只准依赖 core/net/cache/ui/settings + 外部白名单 | 逐域列 dependencies[].name |
| R3 | net/cache/ui/settings 只准依赖 core + 外部（相互不许依赖，除 ui→net 显式豁免——以 arch-02 §2.1 图为准） | 依据 arch-02 Mermaid 边表 |
| R4 | core 零 path 依赖（只准第三方） | manifest_path 前缀过滤 |
| R5 | `app/src/main.rs` 行数 < 300（架构健康信号，arch-02 §2.1） | wc 文件行数 |
| R6 | net/cache/core 源码出现 `use gtk`/`gdk`/`adw` 即失败 | grep crate src 树 |
| B1 | 域 crate 的 Cargo.toml/源码出现 `reqwest`/`mdns_sd`/`tungstenite`/`libmpv` 即失败 | 网络与播放只在 net/media 经信封（arch-02 链 3） |
| B2 | core 出现 `tungstenite`/`libmpv`/`gstreamer` 即失败 | 同 R6 扩展 |
| B3 | 任意成员出现 `async-std`/`mdns`（非 mdns-sd）/`sqlx` 即失败 | arch-05 §5.3 净删除项防回潮 |

失败输出示例（退出码 1，阻断）：`[conflicts] R1 VIOLATION: hermitix-music -> hermitix-media (domain-to-domain edge forbidden)`。

### 4.4 headless 特性落法（让 arch-06 的既定命令可执行）

`cargo check --workspace --no-default-features --features headless` 要求**每个成员都声明该 feature**。裁决：app 为唯一 feature hub（`media=["dep:hermitix-media"]` 式可选依赖映射 + `minimal/standard/full/nightly/headless` 渠道集合），其余 10 个成员各自声明**同名空 passthrough feature**（`[features] media=[] vision=[] ... headless=[]`，由 xtask conflicts R7 一并断言不得漏声明）。原因：保住 arch-06 命令字面不变 + 现有 ci.yml 矩阵写法不变，空 feature 零编译影响。

## 5. 待确认

1. **GitHub 镜像仓权限**：`origin` 需主理人提供 push 权限（gitee 保持 primary）；Actions secrets（CERT_PFX/CERT_PASS，见 ops-02 §6）随镜像一并注入。不落地则 §3 全部空转。
2. **CI 覆盖率上报**：发布流程 §2.2 提到 codecov，但单人场景无外部服务依赖更稳——暂缓，用 `cargo xtask test` 输出行覆盖摘要替代。
3. **windows-latest 的 GNU/MSYS2 组合成本**：首轮若 quality job >12 min，考虑把 quality 拆为 fmt+clippy 双 job 并行（不动门禁只动拓扑）。
