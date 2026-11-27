# ops-02 MSI 打包与体积门禁（devops-engineer / Phase 3）

> 输入依据：arch-02 §2.6（profiles 布局）、arch-04 §4.2/§4.5、arch-05 §5.1/§5.2（WiX+AppInstaller+EV 签名维持）、arch-06（体积硬指标）、pm-02（渠道体积预估）、doc 发布流程/发布流程.md §1.1/§3/§4/§6、docs/决策记录/CEC走系统事件层与卸载数据保留.md（ADR-008）。

## 1. 现状取证

| 项 | 实测 | 证据 |
|---|---|---|
| 旧 Windows 打包 | hermitix-lobby 是 **ZIP 平铺**：copy exe + 10 个 GTK DLL（ucrt64/bin）→ Compress-Archive，无 MSI 无签名 | 备份/旧项目-20261127/hermitix-lobby/scripts/package-windows.ps1 |
| 打包选型 | 发布流程 §4.2 已钦定 **WiX 模板**（Product/UpgradeCode/MajorUpgrade/Feature/ComponentGroup/Shortcut/ProtocolHandler）+ AppInstaller 自动更新 + EV 签名维持 | docs/发布流程/发布流程.md:139-144, §5.2 |
| xtask package | **不存在**（release.yml 空引用） | hermitix-htpc/.github/workflows/release.yml |
| 备份/旧项目-20261127/hermitix-vision/dist | 手工 dist 目录（exe+bat+config.json），无安装程序 | 备份/旧项目-20261127/hermitix-vision/dist/hermitix-vision-pc-windows/ |

## 2. 打包技术选型

| 候选 | 裁决 | 理由 |
|---|---|---|---|
| **WiX Toolset v5（`wix build` 单命令）** | **采纳** | v5 将 candle/light/heat 统一为一个 .NET 单文件工具，单人只需维护一份 .wxs；支持 per-user MSI（`Package Scope="perUser"`，免管理员）；MajorUpgrade 覆盖升级语义成熟；与 §4.1 产物规范（.appinstaller/ARPSYSTEMCOMPONENT）完全对齐 |
| WiX v4 | 否决 | 两遍构建（candle+light）+ 独立 .NET runtime 依赖，AI agents 排障面更大；v5 是其直接后继 |
| Inno Setup / NSIS | 否决 | 产出非 MSI——发布流程 §4.1 的 AppInstaller/WinGet/自动更新链路要求 MSI；ADW 生态（msiexec /qn 静默、修复、ARP 条目）全部要重建 |
| gvsbuild + MSVC + WiX harvest | 否决 | gvsbuild 已在 ops-01 §1.1 否决（工具链分裂），连带否决 |

**安装目录裁决（Program Files vs %LOCALAPPDATA%）**：选 **per-user MSI → `%LOCALAPPDATA%\Programs\hermitix-htpc\<version>\`** 装程序文件；**用户数据一律 `%LOCALAPPDATA%\hermitix-htpc\profiles\<name>\`**（arch-02 §2.6 钦定，与安装目录物理隔离）。
理由：① 家庭 PC 单用户场景，Program Files 只带来 UAC 提权成本；② ADR-008「全部零权限路径」原则一致（HKCU Run 自启也无需管理员）；③ 数据目录在 MSI 组件树**之外**是「升级/卸载不碰 profiles/」的结构性保证（§6.3 红线）。

## 3. GTK4 运行时分发

### 3.1 打包方式：bin/ 平铺 + share/ 数据，否决合并模块

沿用 lobby package-windows.ps1 已验证的平铺模式：DLL 全部放安装根目录（PATH 含自身目录，GTK 按同目录解析），数据资源放 `share\`。合并模块（merge module .msm）在单人场景无收益、排查更贵。

### 3.2 运行时 DLL 清单（MSYS2 UCRT64 ucrt64\bin，全量平铺）

| 组 | DLL | 说明 |
|---|---|---|
| GTK 核心 | libgtk-4-1.dll, libadwaita-1-0.dll, libglib-2.0-0.dll, libgobject-2.0-0.dll, libgio-2.0-0.dll, libgmodule-2.0-0.dll | lobby 清单超集 |
| 文本栈 | libpango-1.0-0.dll, libpangocairo-1.0-0.dll, libpangoft2-1.0-0.dll, libpangowin32-1.0-0.dll, libharfbuzz-0.dll, libharfbuzz-subset-0.dll, libfribidi-0.dll, libthai-0.dll, libdatrie-1.dll | pango 全模块，缺一字体渲染崩 |
| 图形栈 | libcairo-2.dll, libcairo-gobject-2.dll, libgdk_pixbuf-2.0-0.dll, libgraphene-1.0-0.dll, libfontconfig-1.dll, libfreetype-6.dll | |
| GNU 运行时 | libgcc_s_seh-1.dll, libstdc++-6.dll, libwinpthread-1.dll, libintl-8.dll | **gnu toolchain 必带**（ops-01 §1.2 要求③），msvc 路径可省但已裁决单工具链 |
| 编码/依赖 | libxml2-2.dll, libpsl-5.dll, libidn2-0.dll, libunistring-2.dll | URL/network 栈依赖 |

### 3.3 share\ 数据与瘦身

| 资源 | 处置 |
|---|---|
| `share\glib-2.0\schemas\gschemas.compiled` | 必带（GTK4 设置读取）；源 .gschema.xml 可不带（编译产物足够） |
| `share\icons\Adwaita\` | 只保留 symbolic + 16/22/24/scalable 子集，删 48/512——adwaita-icon-theme 完整约 20MB |
| `share\locale\` | 只保留 en、zh_CN、zh_TW 的 .mo，其余删除（家庭场景双语，瘦身 ~5MB） |
| `lib\gdk-pixbuf-2.0\2.10.0\loaders\` | **必带 loaders.cache + png/jpeg loader DLL**（缩略图/封面渲染，不带则图片空白） |
| Glade/.glade、GIR typelib、开发头、.a | **不声明分发**——四客户端 UI 全部代码构建（无 .glade），typ elib 仅开发期 |
| sqlite3 DLL | **禁止分发**：rusqlite bundled 静态链入，禁带系统 sqlite3-0.dll 防版本漂移（arch-05 §5.1 bundled 红利） |
| HEIC | 零分发：vision 走 Windows WIC（备份/旧项目-20261127/hermitix-vision/.../heic_preview.rs，arch-06「windows WIC crate」） |
| 模板/GIR 生成物 | xtask package 时按 `share\{glib-2.0,icons,locale}` 白名单枚举，杜绝整目录误拷 |

### 3.4 mpv 处置（外挂二进制的发现与降级）

mpv **不打包**（arch-06 §进程模型 豁免声明）。运行时发现顺序（沿用 备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/src/player.rs:13-15 实证）：`HERMIT_MPV` 环境变量 → winget/shichiro.mpv 常见安装路径 → PATH。缺失降级链（写死，不「视情况」）：① 播放入口置灰 + 引导条（一键 winget install shinchiro.mpv）→ ② 服务端转码地址可用则转码播（media transcode.rs 既有）→ ③ 均不可：播放请求拒绝 + app.log 留痕（禁止静默失败）。首次安装向导提示 mpv 为可选组件。

## 4. 渠道体积预算表

**数字性质声明**：唯一实测锚点是 lobby「debug exe 225MB → strip+thin LTO 预计 <30MB」（arch-06 引用 lobby/apps/desktop/Cargo.toml:29）；下表「exe」列为基于五域 crate 规模（media 4.5k/vision 6.4k/lobby 12.8k）的预算值，**GTK 基线在 M1 打包首次实测后回填校准**（pm-02 M1 出口同理）。

| 渠道 | features（域） | exe 预算 | GTK 运行时基线（解压） | **安装体积上限（硬门）** | MSI 压缩后估计 |
|---|---|---|---|---|---|
| headless | 无域（core/net/cache+CLI 壳） | ~8 MB | 0（无 GTK） | ~8 MB | ~4 MB |
| minimal | media, vision | ~32 MB | ~40 MB | **≤45 MB**（arch-06） | ~20 MB |
| standard | media, vision, lobby | ~42 MB | ~40 MB | **≤60 MB**（pm-02 §1） | ~28 MB |
| full | standard + music + book | ~52 MB | ~40 MB | **≤70 MB**（arch-06） | ~33 MB |
| nightly | = full + 实验特性 | ~52 MB | ~40 MB | ~70 MB | ~33 MB（pdb 不进 MSI） |

- minimal/standard/full 是 arch-06 与 pm-02 的**硬门**（CI 可执行，见 §5）；nightly 是参考上限。
- features 组合以 ops-01 §4.4 的 app feature hub 为准；budget 表的域组合与发布流程 §1.2 flag 矩阵对齐。

## 5. 体积门禁与归档

| 门禁 | 数字 | 超标处置顺序 |
|---|---|---|
| MSI artifact 大小 | minimal ≤20 MB / standard ≤28 MB / full ≤33 MB | ① 切 `profile.release-lto`（fat LTO，Cargo.toml 已备）→ ② locale/icon 再裁剪 → ③ 渠道降级发 minimal（arch-04 §4.5 全局兜底）→ ④ 人工裁决，**禁止悄悄扩限** |
| 安装后目录 | 同 §4 上限 | 同左；xtask size-gate 同时扫描 share\ 白名单外文件 |
| 冷启动 P95 | <3s（arch-06） | ops-03 §4 埋点回归 |

- 实现：`cargo xtask size-gate --channel <c>`（xtask/Cargo.toml 内嵌上限表 + SHA256 计算），release.yml 与 nightly 构建均调用；结果写入 artifact 元数据（`size-report.json`）。
- **release 归档清单**（对齐发布流程 §4.1）：`hermitix-htpc-{channel}-{version}-x64.msi` / `-portable.zip` / `.sha256` / `{channel}.appinstaller` / `-x64.pdb.zip`（内部，90 天）/ `RELEASE_NOTES_{channel}_{version}.md`；MSI/ZIP/SHA256/appinstaller 永久保留，pdb.zip 保留 90 天（崩溃符号回填）。

## 6. 安装 / 升级 / 卸载

### 6.1 安装

- 静默：`msiexec /i hermitix-htpc-standard-1.2.3-x64.msi /qn /norestart /l*v install.log`；per-user 无 UAC（§2）；协议/快捷方式/ARP 条目由 WiX Feature 声明（发布流程 §4.2）。
- **职责边界（红线）**：安装程序只装「程序文件 + GTK 运行时 + share 瘦身件 + 快捷方式」，**不读旧客户端数据、不做迁移、不写 profiles/**。旧客户端检测与数据导入是 app 首次启动向导（F5，arch-02 §2.6）的职责；安装程序连旧客户端路径都不知道，从结构上消除「安装期改用户数据」的风险。
- HKCU Run 自启键（ADR-008）由 app 设置页写，不由 MSI 写（用户可控可撤销，卸载不误删他人软件键）。

### 6.2 升级

- 同 `UpgradeCode` + `MajorUpgrade`：新版本安装即覆盖 exe/运行时/share；`%LOCALAPPDATA%\hermitix-htpc\` **原样保留**（不在组件树内，§2 结构性保证）；升级 kiosk/HKCU Run 由 app 自管不受影响。
- 跨大版本降级需先卸载新版（MSI 语义，写入手册/FAQ）；AppInstaller `ForceUpdateFromAnyVersion` 控强更策略（发布流程 §5.1）。

### 6.3 卸载

- ADR-008 钦定：**卸载保留用户数据**；彻底清除走设置页显式动作（app 内「清除本 Profile 数据/卸载并抹除」）。
- 卸载 UI 提示文案固定：`已保留 %LOCALAPPDATA%\hermitix-htpc\ 下的配置、缓存与数据库；如需彻底删除请打开 设置→关于→抹除数据。`（安装程序 zero-touch，提示由 app 卸载前弹窗承担，见 §6.1 边界）。
- 升级/卸载/重装全流程是 CI/人工验收项（pm-02 M1 出口「安装/卸载/重装全流程绿」）：`msiexec /x /qn` → profiles 目录树快照比对 → 重装 → 三实例并行（arch-06 §多 Profile）。

### 6.4 首次启动迁移向导（app 职责，非安装程序）

检测源（arch-02 §2.6）：media SQLite `cfg.last_server/last_token`、vision config.json、lobby theme.txt/hermit.db server 行；写入新 Profile 后旧客户端继续写自己的旧目录（双向不踩，arch-04 §4.2）；迁移结果与来源写入 app.log（ops-03 §4）。

## 6.5 WiX 关键配置（可直接照抄的 .wxs 要点）

```xml
<Product Id="*" UpgradeCode="GUID-FIXED" Name="hermitix-htpc ({channel})"
         Language="1033" Version="$(var.Version)" Manufacturer="hermitix team">
  <Package Scope="perUser" InstallerVersion="500" Compressed="yes" />
  <MajorUpgrade DowngradeErrorMessage="新版本已安装，请先卸载。" />
  <Property Id="ARPSYSTEMCOMPONENT" Value="1" />   <!-- 发布流程 §4.2 钦定 -->
  <!-- 组件树仅含 bin/ 与 share/ 白名单；%LOCALAPPDATA%\hermitix-htpc 零组件 -->
</Product>
```

- `UpgradeCode` 全渠道共用同一 GUID（渠道差异只在 Name 与产物），`Product Id="*"` 每次构建变化驱动 MajorUpgrade。
- `Scope="perUser"` 即无需管理员；安装目录默认 `%LOCALAPPDATA%\Programs\hermitix-htpc\[Version]`。
- xtask package 用 `wix build -arch x64 -d Version=<full-version> -o dist\`，版本号含渠道后缀（发布流程 §1.1，如 `1.2.3-minimal`）。
- 文件枚举：bin/ DLL + exe 共约 45 项、share/ 白名单目录（§3.3），全静态手写在 .wxs——单人可维护，避免 heat 依赖构建期探测。

## 6.6 安装排障表（值班/自助，FAQ 同步）

| 症状 | 根因 | 处置 |
|---|---|---|
| 安装即「另一版本正在安装」 | Windows Installer 互斥锁残留 | 重启或 `msiexec /unregister` 后重试 |
| 启动即缺 DLL 弹窗 | MSI 组件漏枚举（常见 libgcc_s_seh-1） | xtask size-gate 增加「45 DLL 全枚举」断言 |
| 界面无图标 | adwaita-icon-theme/gschemas.compiled 未进 share | 验收清单 §8 第 3 项 |
| 升级后数据「消失」 | profiles/ 被误加入组件树 | 结构性红线，结构上不可能（§2）；若复现即 MSI 缺陷 P0 |
| mpv 无反应 | mpv 未安装/未在 PATH | §3.4 降级链 |

## 7. 待确认

1. **EV 代码签名证书**：无证书则降级「检测+手动下载」（pm-02 M3 已列此降级）；有证书后 xtask sign 的 `signtool` 时间戳服务器地址需定（digicert/globalsign 择一，SmartScreen 信誉依赖）。
2. **CDN/更新源**：发布流程 §2.6 写 AWS S3/CloudFront——家庭内网自用是否改用局域网 HTTP/GitHub Releases 托管，影响 .appinstaller base-url（origin 镜像仓落地后建议 GitHub Releases 起步，零成本）。
3. **体积基线回填**：M1 打包首次实测后，§4 表 exe 列数字需以真实值替换，并同步 pm-02（standard ~60MB 假设值校准）。
