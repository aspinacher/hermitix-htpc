# SEC 真机回归脚本归档（2026-12-06）

- 来源：hermitix-htpc-server/scripts/ 的 Base 改写件（127.0.0.1:18080 → 10.110.120.10:18081）。
- verify-lobby-gate.ps1：门 1 回归（LOBBY_EXIT=0 已过）——注册 regprobe 后传账号参数跑。
- media-smoke.ps1：media 冒烟（7 PASS 1 FAIL）——剩 media/upload 500（S3 endpoint 读到 localhost:9000，注入 env 未生效）。
- 修复路径：核对 media-plugin 的实际配置键（env 变量名或 application.yml media 段优先级），修正 docker run 的 -e 后重跑本目录脚本。
## 第二批（2026-12-06 深夜）

- music-smoke.ps1：PASS=9 FAIL=0（门 1+media+music 三连后追加）。
- vision-smoke.ps1：PASS=8 FAIL=0（scan 步 2026-12-06 已随案例 B 修复恢复显式断言）。
- book-smoke.ps1：PASS=2 FAIL=0+SKIP（远程书库为空，读口已验证；灌书后可跑进度往返）。
- learn-smoke.ps1：PASS=8 FAIL=0（decks/review/stats 读口+卡组建删往返；DELETE 口径=204）。
- 口径备忘：DELETE 状态码各域不同（music/learn=204、vision=200），冒烟按实际断言勿想当然。
## 第三批（2026-12-06 收尾）

- docs-smoke.ps1：PASS=10 FAIL=0（list/tags 读口+octet-stream 上传+列表含+块 CRUD+404 gone）。
- 口径备忘续：docs 上传=query(title/format)+裸 octet-stream 体（非 multipart）；列表=data.items 分页信封；
  块 PUT 需带 version（乐观锁）；docs 块 DELETE=200（music/learn=204、vision=200）。
- 至此 dev01 冒烟域：门 1+lobby、media、music、vision、learn、book(读口)、docs——八域全绿/读口全通；
  office 端点多为 planned 未注册（契约清单实证），无冒烟可写（待服务端端点落地）。
## 补登记（2026-12-12 第 148 轮登记覆盖核查）

- contract-check.ps1：契约 diff 脚本（基线文件 vs 运行中宿主 /routes 双向 diff，`-Baseline contracts/lobby-contract-baseline.txt -Base <url>`）——此前在仓在跑未入册，本轮补齐。
- lobby-contract-baseline.txt：contract-check.ps1 的**基线数据文件**（/routes 清单期望快照）——随脚本一并登记。
- 核查方法（第 148 轮）：README 文本逐文件名 Contains 覆盖（**勿用 -Escape 与 -SimpleMatch 并用**——两参数互相破坏致假阴性，本轮首查误报 9 个未登记，复核后实缺 2 个）。

## 第四批（2026-12-07 M7-h 标签管理面）

- tag-verify.ps1（真机正反案例，dev01:18081，regprobe 账号）：
  建图库 200 → 建标签 200 → 列含 200 → 删标签 200 → 列无 200 → 删不存在 **404**；
  反例：空名 **400** 拒；逗号名 **200 接受**（服务端不拒分隔符——客户端 tag_guard 本地预检是唯一闸门，
  已登记 Q 项：是否服务端也拒 csv 分隔符防其他客户端破坏聚合列语义）。
- 环境注记（2026-12-07 15:55 实测）：dev01 compose 依赖栈被重建后 server 旧进程 data-plugin 连不上
  新 mysql → 16 插件中 10 个 FAILED（auth/data/vision/media/music/book/learn/lobby/docs/audit），
  docker restart htpc-server 后全 STARTED——**依赖栈重建后必须重启 server**（无自动重试）。
- 真机无 GET /api/vision/galleries（404）——UI 标签流程改为「当前筛选相册 id=gallery_id」，
  无筛选=显式提示先选相册；桥不猜默认图库。
## 第五批（2026-12-07 book 写口补口 + 服务端校验缺口 Q3）

- book-smoke.ps1 升级：PASS=7 FAIL=0。幂等纪律=优先复用 title 前缀 __smoke_ 的既有书
  （book 无删除端点，禁累积造数；当前库内 __smoke_book 一件为受控造数）。
  正例：list、进度 PUT 到 GET 往返（position=smoke-pos-01 回读一致）；反例：进度打不存在书 404。
- 文档化反例：直打服务端 percent=150 返回 200 接受（服务端不校验越界=缺口；客户端不走此路，
  域层 save_progress 先 clamp(0,100) 再发，单测 save_progress_clamps_out_of_range_percent 覆盖）。
- Q3（新增，同类 Q1）：服务端校验缺口二连=标签名不拒逗号分隔符、进度不校 percent 越界；
  客户端 guard/clamp 是唯一闸门，待用户终裁服务端是否同拒。
- 落盘纪律：PowerShell 脚本含中文必须 utf8-BOM（无 BOM 时 -File 按 ANSI 解析，中文引号被吞致字符串丢尾）。

## 第六批（2026-12-07 round2：learn 卡片/刻度写口补口 17/0 + 工作区门禁核验）

- 工作区三门禁先核验：fmt 0 / clippy -D warnings 0 / test **1058 全过**（40 test result 行求和），无回归。
- learn-smoke.ps1 升级：**PASS=17 FAIL=0**。新增：卡片造→列含→删→列无；review 刻度正例
  （grade=2 后 SM-2 排程推进 intervalDays≥1）；反例三条——grade=4 越界 **400**、grade=-1 **400**
  （服务端 grade 须 0~3 校验正确）、打不存在卡片 **404**。
- 口径备忘续：learn 的 card/deck DELETE 为 **204**（music 204、vision tag 200、book 无删端点）——各域不同，按实际断言。
- 探测纪律兑现：review 体字段名不猜——grep 服务端 LearnEndpoints.grade handler 拿 grade 0~3 约束再验（LearnOwnershipTest 里 {"grade":2} 为证）。
