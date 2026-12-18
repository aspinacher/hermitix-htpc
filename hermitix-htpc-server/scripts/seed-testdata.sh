#!/usr/bin/env bash
# seed-testdata.sh — dev01 测试数据播种批入口（第288轮·用户口径「测试数据太少了」）。
#
# 职责：依赖检查（ffmpeg/node）→ 日志目录 → 委托 seed/seed-run.mjs（真正的播种引擎）→ 透传退出码。
# 体量/模式/幂等/wipe/scale 参数化的全部逻辑在 seed/seed-run.mjs 与 seed/seed-*.mjs（本脚本只做外壳）。
#
# 用法: ./seed-testdata.sh [--seed|--wipe|--force] [--scale=base|3y] [--dry-run] [逐域覆盖] [连接/路径选项]
# 详见: ./seed-testdata.sh --help
#
# 铁律：失败不静默（任一步失败 → 非零退出 + 日志）；SEED- 前缀纪律（全部播种项可整批 wipe）。

set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/../.." && pwd)"
LOG_DIR="$REPO_ROOT/.localdata/seed-work"
ENGINE="$HERE/seed/seed-run.mjs"

# ---------- --help 直出 ----------
for arg in "$@"; do
  case "$arg" in
    --help|-h) exec node "$ENGINE" --help ;;
  esac
done

# ---------- 依赖检查（失败不静默） ----------
missing=()
command -v node >/dev/null 2>&1 || missing+=("node")
command -v ffmpeg >/dev/null 2>&1 || missing+=("ffmpeg")
if [ ${#missing[@]} -gt 0 ]; then
  echo "[FATAL] 缺少依赖: ${missing[*]}（播种需 ffmpeg 生成照片/音乐/视频资产；node 跑引擎）" >&2
  exit 2
fi
if [ ! -f "$ENGINE" ]; then
  echo "[FATAL] 引擎缺失: $ENGINE" >&2
  exit 2
fi

# ---------- 默认连接口径（env 可覆盖；flag 优先） ----------
export SEED_BASE="${SEED_BASE:-http://10.110.120.10:18082}"
export SEED_USER="${SEED_USER:-aspinacher}"
export SEED_PASS="${SEED_PASS:-password}"

# ---------- 日志 ----------
mkdir -p "$LOG_DIR"
TS="$(date +%Y%m%d%H%M%S)"
LOG_FILE="$LOG_DIR/seed-$TS.log"
echo "[seed] log → $LOG_FILE"

# ---------- 执行（tee 双写；退出码透传） ----------
set +e
node "$ENGINE" "$@" 2>&1 | tee "$LOG_FILE"
RC=${PIPESTATUS[0]}
set -e

if [ $RC -ne 0 ]; then
  echo "[seed] FAILED rc=$RC（日志: $LOG_FILE）" >&2
else
  echo "[seed] DONE rc=0（日志: $LOG_FILE）"
fi
exit $RC
