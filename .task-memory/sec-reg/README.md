# SEC 真机回归脚本归档（2026-12-06）

- 来源：hermitix-htpc-server/scripts/ 的 Base 改写件（127.0.0.1:18080 → 10.110.120.10:18081）。
- verify-lobby-gate.ps1：门 1 回归（LOBBY_EXIT=0 已过）——注册 regprobe 后传账号参数跑。
- media-smoke.ps1：media 冒烟（7 PASS 1 FAIL）——剩 media/upload 500（S3 endpoint 读到 localhost:9000，注入 env 未生效）。
- 修复路径：核对 media-plugin 的实际配置键（env 变量名或 application.yml media 段优先级），修正 docker run 的 -e 后重跑本目录脚本。