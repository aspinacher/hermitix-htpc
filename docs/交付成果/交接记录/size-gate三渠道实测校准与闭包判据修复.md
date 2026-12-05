# 交接文档：size-gate 三渠道实测校准 + 闭包系统目录判据修复（D-PKG-01/02）

日期：2026-12-05｜批次：REL-1 剩项收官（PKG-01 / PQ6）｜状态：已收官（三渠道红线全部实测校准，门禁正负例闭环）

## 1. 任务目标

REL-1 注册剩项「standard/full 上限行仍推定待 M2/M4 校准」：在现行运行时上对 minimal/standard/full 三渠道做实测定标（安装目录 + MSI 双上限 + DLL 全枚举），并把「推定值」换成有实测背书、带回归余量的红线值。

## 2. 完成范围

- **D-PKG-01（scripts/packaging/dll_closure.py 系统目录判据缺陷，已修）**：system_dirs() 以原始 `os.path.join(sysroot, ...)` 产物参与比较，而 found 路径侧用 `os.path.abspath`（恒归一为反斜杠）——当 SystemRoot 形变（嵌套 bash 调用下实测带尾斜杠/正斜杠，得 `C:\WINDOWS/System32` 混合形）时两侧不同形，**System32 全家被误判为非系统 DLL 捆进闭包**（实测 105 DLL/91.7MB，gate「白名额外文件」随即抓到 73 个系统 DLL）。修法=新增 `norm_dir`（normcase+abspath）单一归一化函数，BFS 跳过与 bundled 收集两处比较同侧同形；docstring 记录判据。修复后实测：闭包 105→**61 DLL/44.9MB，系统泄漏 0、未解析 0**。
- **D-PKG-02（size-gate.toml DLL 清单按运行时迁移重录）**：本机 GTK 运行时已由旧机 gvsbuild（无 lib 前缀命名）迁移至 MSYS2 ucrt64（lib 前缀 mingw 命名，且 libgtk-4-1.dll 静态链入 GStreamer 媒体栈 13 个）。按 dll_closure 当前真实闭包重录 [[dlls]]=bundled 61 + system 4（原 36 条为旧机命名，与新运行时完全不同构——不重录则白名额外文件恒红）。
- **三渠道实测校准**（彩排链=冒烟→PE 闭包→staging→WiX MSI→size-gate，复刻 release.sh 3~5b 段，脚本 .tmp/rehearse-size-gate.sh）：
  - minimal（features=media）：exe 1.6MB + 闭包 44.9MB → 装机 46.5MB / MSI 15.7MB；
  - standard（media,vision,lobby）：exe 6.4MB + 闭包 44.9MB → 装机 51.3MB / MSI 17.8MB；
  - full（七域）：exe 7.0MB + 闭包 44.9MB → 装机 51.9MB / MSI 18.0MB。
  - 上限策略（写入 toml 头注）：实测 ×1.15（装机）/ ×1.25（MSI）向上取整到 5MB/1MB——留 15~25% 回归余量（locale/资源增长）而不放松到放任过捆。校准值：minimal 55/20、standard 60/23、full 60/23（原 full 70/33、standard MSI 28、minimal MSI 30 均为推定）。
- GStreamer 栈入册依据实证：libgtk-4-1.dll import 表直链 libgstreamer/libgstplay/libgstvideo 等（importlib 探针复判），装必备非可裁项；gvsbuild→MSYS2 迁移的体积代价（+9MB 闭包）如实入账。

## 3. 关键改动与决策

- **修判据而非扩清单**：D-PKG-01 的初象是「清单缺 DLL」，扩清单可让门禁变绿但会把 System32  DLL 永久捆进安装包——按缺陷分类学判为判据缺陷（比较两侧不同形），修 norm_dir 从源头恢复「系统 DLL 不捆」语义。
- **校准收紧而非放宽**：full 装机上限 70→60、MSI 33→23；standard MSI 28→23；minimal MSI 30→20——三行全部以实测为基，红线只保留回归余量。
- **彩排不进发版链**：本批只做实测定标，不动版本号/tag/Release（release.sh 全链另跑）；彩排脚本留 .tmp（gitignore），结论入 toml 头注与本文档。

## 4. 验证方式及结果

- 红绿闭环（门禁自身）：修复前闭包（105 DLL）喂 standard 门禁 → **FAIL**（装机 98.1MB>60 + 73 个白名额外系统 DLL）；修复+校准后三渠道 → **全 PASS**（minimal 46.5/15.7、standard 51.3/17.8、full 51.9/18.0，DLL 61/61、payload 3/3）。
- 三渠道装机冒烟各 smoke-ok（release 二进制 + MSYS2 运行时，隔离数据目录）。
- xtask 40/40（size_gate 8 单测含 toml 解析全节）；本批无 Rust 代码变更。

## 5. 已知限制或风险

- 闭包含 GStreamer 媒体栈（MSYS2 gtk4 构建特性）：若后续换回 gvsbuild/静态链接 GTK，清单与体积需按同一彩排链重标（脚本可复用）。
- 上限余量 15~25% 含 locale 增长假设；若开捆 share/locale（wxs 补装待裁项落地）需重校。
- 真机安装彩排（msiexec 装/卸/残留）未在本批重跑——v0.1.1 链已验过安装形态，本批只改体积数据与判据；下次正式发版（release.sh）全链含装机冒烟。

## 6. 未完成事项

- wxs 补装 LICENSE/config.example.toml（待裁项，落地后 payload_files 与实测同变，需重校）；AppInstaller 更新链/MSI 签名；W4+ rusqlite 重写批；Q9 COM-12；learn 真实 MySQL 端点级回归；真机回归队列。

## 7. 后续接手所需上下文

- 关键文件：scripts/packaging/dll_closure.py（norm_dir 判据）、scripts/packaging/size-gate.toml（三渠道上限+61 DLL 清单+校准头注）。
- 复现实测链：bash .tmp/rehearse-size-gate.sh <channel> <version>（需 PATH= Rust/Git/MSYS2/Python + wix + python3 shim；.tmp 已 gitignore）。
- 负例复现：把修复前闭包子目录（.tmp/runtime-probe，105 DLL）喂 `cargo xtask size-gate` 必红。
