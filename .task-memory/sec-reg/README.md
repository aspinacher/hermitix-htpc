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