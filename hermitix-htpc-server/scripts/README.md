# scripts/ 资产登记册（规则：仓库正式脚本统一登记口径）

> 登记纪律（.task-memory/goal-plan.md 脚本资产审计条）：一次性脚本禁止落盘于 .tmp/ 之外；
> 可重复验证必须晋升为受治理资产——本目录（仓库正式脚本）或 .task-memory/sec-reg/（真机回归存档）。

## 构建与部署

| 脚本 | 用途 | 用法 | 依赖/注意 |
|---|---|---|---|
| build.ps1 | JDK25 定位 → maven 全量构建 → 组装 dist/（app.jar + plugins/<Plugin-Id>/） | -JavaHome <jdk> -Maven <mvn.cmd>（默认路径已漂移，**必须显式传**） | 纯 ASCII（PS 5.1 + GBK 教训，勿写中文）；构建成败**只以退出码判定**（mvn stderr WARNING 会被当 NativeCommandError） |
| deploy-dev01-jar.sh | dev01 全量部署：容器重建 + bind dist:/app:ro + 健康轮询 | scp -r dist scripts/deploy-dev01-jar.sh root@10.110.120.10:/opt/hermitix-server/ 后 ssh root@10.110.120.10 "RUSTFS_PUBLIC=http://10.110.120.10:19000 bash /opt/hermitix-server/scripts/deploy-dev01-jar.sh" | **server-host/api 变更必须走本脚本**（jar 优先于 dist/com，直 scp classes 无效）；原地 temurin 镜像不拉取 |
| deploy-dev01.sh | dev01 早期部署脚本（历史） | 同域名 | 保留兼容；新部署用 deploy-dev01-jar.sh |
| ffmpeg-b3.sh | dev01 容器静态 ffmpeg 幂等重放（第231轮，路径B musl 静态） | 由 deploy-dev01-jar.sh 自动调用，或 `bash ffmpeg-b3.sh [容器名]`；包存宿主 /opt/hermitix-server/ffmpeg-static/ffmpeg-musl.tar.gz（53MB），装过则跳过 | 依赖 apk fetch --recursive 首次取包；海报/转码/章节探测三链依赖

## 验证链（四层，新资产均已登记）

| 脚本 | 层 | 用途 | 用法 |
|---|---|---|---|
| verify-local.ps1 | **本地链入口** | fmt→clippy→conflicts→web-console maven test→render-harness 双页，一条命令 | ./scripts/verify-local.ps1（无需 dev01；任一失败报步骤名 exit 1） |
| render-harness.js | **渲染执行** | vm + DOM stub + fetch 假数据（形状抄自 dev01 实测），**真实执行**双 SPA 全部 load/render 入口，happy + hostile 两相（16 组 null/缺字段 payload） | node scripts/render-harness.js [console 或 media]（抓 node --check 与冒烟都失明的运行时错） |
| console-smoke.ps1 | **live 端点** | dev01 全链回归 25 查：登录+11 端点+learn 三查+分页三探针+安全四头+section 平衡+id 完整性双查 | ./scripts/console-smoke.ps1 -Base <url> -User <u> -Password <p>（**凭据必填零硬编码**；判据配输出内容看，退出码可能残留） |
| gate3.sh | **live 端点（门3）** | 16 插件关键端点批量真跑 PASS/FAIL 汇总 | BASE=... GATE3_USER=u GATE3_PASS=p bash scripts/gate3.sh（需 admin 角色） |
| contract-check.ps1 | **契约 diff** | 基线文件 vs 运行中宿主 /routes 双向 diff | -Baseline contracts/lobby-contract-baseline.txt -Base <url> |
| verify-lobby-gate.ps1 | **门1 回归** | lobby 域回归 | 注册 regprobe 后传账号参数跑（sec-reg 有同宗存档） |
| media-smoke.ps1 | **域冒烟** | media 域冒烟（分类 CRUD 往返+媒体列表） | -Base <url> -User <u> -Pass <p> |

## 工具

| 脚本 | 用途 |
|---|---|
| sync-gitee.ps1 | gitee 同步推送 |

## 新脚本入册纪律

1. 新增可重复验证资产 → 先落本目录（或 sec-reg），**同步更新本 README**（用途/用法/依赖三列齐）。
2. 凭据类参数一律必填不默认（测试数据零硬编码）。
3. 输出须有机器可判摘要行（PASS=/SUMMARY/VERIFY_LOCAL_OK 等），退出码 0/1/2 语义固定。
4. PowerShell 脚本含中文必须 UTF-8 with BOM（PS 5.1 按 ANSI 解析会吃引号）——推荐直接纯 ASCII。
