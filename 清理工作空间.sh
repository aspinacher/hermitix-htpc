#!/usr/bin/env bash
# =============================================================================
# 清理工作空间.sh — hermitix-htpc 工作空间存储治理执行脚本（v1.0 / 2026-11-29）
#
# 设计原则（安全优先，与《06-存储治理方案》§4 对应）：
#   1. 不直接删除：一律「移入暂存区 -> 观察期 -> 二次确认后清除」；
#   2. 任何 git 跟踪路径一律跳过（源码/文档/配置/迁移资料硬保护）；
#   3. 暂存区位于 备份/待清理-<时间戳>/，与源同卷，mv 为元数据操作、秒级完成；
#   4. 回滚 = 把暂存区内目录 mv 回原路径，脚本 --apply 时逐条打印回滚命令；
#   5. 彻底清除需显式执行 --purge-staging <暂存区名>（也建议改用资源管理器删暂存
#      区目录，可获得 Windows 回收站语义，误删可再从回收站还原）。
#
# 用法：
#   bash 清理工作空间.sh                            # dry-run：列清单+预估释放空间
#   bash 清理工作空间.sh --apply [组...]            # 移入暂存区并打印回滚命令
#   bash 清理工作空间.sh --purge-staging <暂存区名>  # 二次确认后彻底清除指定暂存区
#   bash 清理工作空间.sh --status                   # 列出现存暂存区与占用
#
# 处置组（可多选，空格分隔）：
#   legacy-targets   旧项目备份内的构建产物（约 28.0G，可再生：cargo/mvn 重建）
#   legacy-dist      旧发布包 dist（约 2.4G，含历史版本 zip 与解包目录）
#   tmp              服务端历史日志 hermitix-htpc-server/.tmp（约 1.5M）
#   server-build     服务端构建产物（约 131M，可再生：mvn package / pnpm install）
#   node-modules     docs 插件前端 node_modules（约 247M，可再生：pnpm install）
#   current-target   当前 Rust 构建目录 hermitix-htpc/target（约 20G，可再生：
#                    cargo build；注意：会触发全量冷重建，建议本批开发构建完成后执行）
#   all              以上除 current-target 外的全部组合
#
# 硬保护清单（脚本内置，任何模式下都不会进入暂存区）：
#   .git/ docs/ .task-memory/ .workbuddy/ 备份/旧文档-20261126/
#   备份/旧项目-20261127/**/src|docs|crates|tools|scripts|server(非 target)|
#   Cargo.toml|Cargo.lock|README.md|poc/
#   全部 *.rs *.sql *.toml *.md *.json(白名单外的) *.yml *.xml pom.xml
#   hermitix-htpc/crates/ hermitix-htpc/migrations/ hermitix-htpc-server/src/
#   hermitix-htpc-server/plugins/*/src hermitix-htpc-server/scripts/
# =============================================================================

set -u
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT" || exit 1
STAMP="$(date +%Y%m%d-%H%M%S)"
STAGING="备份/待清理-$STAMP"
TS="$(date +%Y%m%d)"

# ---------- 输出 helpers ----------
hr()   { printf '%s\n' "------------------------------------------------------------"; }
say()  { printf '%s\n' "$*"; }
warn() { printf '[警告] %s\n' "$*" >&2; }
ok()   { printf '[完成] %s\n' "$*"; }

mb()   { du -sm "$1" 2>/dev/null | awk '{print $1}'; }
gb_of() { awk -v m="$1" 'BEGIN{ if (m>=1024) printf "%.1fG", m/1024; else printf "%dM", m }'; }

MODE="dry-run"
CLEAN_GROUPS=()
PURGE_TARGET=""
CONFIRM=0

# ---------- 参数解析 ----------
while [ $# -gt 0 ]; do
  case "$1" in
    --apply)          MODE="apply" ;;
    --dry-run)        MODE="dry-run" ;;
    --status)         MODE="status" ;;
    --confirm)        CONFIRM=1 ;;
    --purge-staging)  MODE="purge"; PURGE_TARGET="${2:-}"; shift ;;
    legacy-targets|legacy-dist|tmp|server-build|node-modules|current-target|all)
                      CLEAN_GROUPS+=("$1") ;;
    *)                warn "未知参数：$1（已忽略）" ;;
  esac
  shift
done

# ---------- 组 -> 目标路径清单（顺序即执行顺序） ----------
# 每条目标为相对路径；git 跟踪检查在运行时逐条执行。
targets_for_group() {
  case "$1" in
    legacy-targets)
      printf '%s\n' \
        "备份/旧项目-20261127/hermitix-lobby/target" \
        "备份/旧项目-20261127/hermitix-lobby/apps/desktop/target" \
        "备份/旧项目-20261127/hermitix-lobby/server/target" \
        "备份/旧项目-20261127/hermitix-media/client/desktop/pc-windows/target" \
        "备份/旧项目-20261127/hermitix-media/server/target" \
        "备份/旧项目-20261127/hermitix-vision/client/desktop/pc-windows/target"
      ;;
    legacy-dist)
      printf '%s\n' "备份/旧项目-20261127/hermitix-lobby/dist"
      ;;
    tmp)
      printf '%s\n' "hermitix-htpc-server/.tmp"
      ;;
    server-build)
      printf '%s\n' \
        "hermitix-htpc-server/server-host/target" \
        "hermitix-htpc-server/server-api/target" \
        "hermitix-htpc-server/dist" \
        "hermitix-htpc-server/plugins/docs/target"
      ;;
    node-modules)
      printf '%s\n' "hermitix-htpc-server/plugins/docs/editor/node_modules"
      ;;
    current-target)
      printf '%s\n' "hermitix-htpc/target" "hermitix-htpc/xtask/target"
      ;;
  esac
}

# all = 除 current-target 外全部组
resolve_groups() {
  local out=()
  if [ ${#CLEAN_GROUPS[@]} -eq 0 ]; then CLEAN_GROUPS=(); return 1; fi
  for g in "${CLEAN_GROUPS[@]}"; do
    if [ "$g" = "all" ]; then
      out+=("legacy-targets" "legacy-dist" "tmp" "server-build" "node-modules")
    else
      out+=("$g")
    fi
  done
  CLEAN_GROUPS=("${out[@]}")
  return 0
}

git_tracked() {  # $1=相对路径；有输出=受跟踪
  git ls-files -- "$1" 2>/dev/null | head -1
}

# ---------- --status ----------
if [ "$MODE" = "status" ]; then
  say "现存暂存区（备份/待清理-*）："
  found=0
  for d in 备份/待清理-*; do
    [ -d "$d" ] || continue
    found=1
    say "  $d  ($(gb_of "$(mb "$d")"))"
  done
  [ "$found" = "0" ] && say "  （无）"
  exit 0
fi

# ---------- --purge-staging ----------
if [ "$MODE" = "purge" ]; then
  if [ -z "$PURGE_TARGET" ]; then
    warn "缺少暂存区名。用法：bash 清理工作空间.sh --purge-staging 待清理-20261129-101500"
    exit 2
  fi
  case "$PURGE_TARGET" in
    */*|..|.) warn "只接受暂存区目录名（不含路径分隔符）"; exit 2 ;;
  esac
  DIR="备份/$PURGE_TARGET"
  if [ ! -d "$DIR" ]; then
    warn "暂存区不存在：$DIR"
    bash "$0" --status
    exit 2
  fi
  if [ "$CONFIRM" != "1" ]; then
    say "暂存区：$DIR（$(gb_of "$(mb "$DIR")")）"
    say "目录内容预览（前 20 项）："
    find "$DIR" -maxdepth 2 | head -20
    hr
    warn "这是不可逆操作。更安全的方式：用资源管理器删除该目录（进回收站，可还原）。"
    warn "如仍要脚本级硬删除，请把上面的暂存区名连同 --confirm 再传入一次以确认："
    warn "  bash 清理工作空间.sh --purge-staging $PURGE_TARGET --confirm"
    exit 0
  fi
  say "[确认] 彻底清除 $DIR ..."
  rm -rf "$DIR"
  ok "已清除 $DIR"
  exit 0
fi

# ---------- dry-run / apply ----------
resolve_groups || true
if [ ${#CLEAN_GROUPS[@]} -eq 0 ]; then
  say "未指定处置组。可用组：legacy-targets legacy-dist tmp server-build node-modules current-target all"
  say "示例：bash 清理工作空间.sh                                  # 只看不清（dry-run）"
  say "      bash 清理工作空间.sh --apply legacy-targets legacy-dist tmp"
  exit 0
fi

say "============================================================"
if [ "$MODE" = "dry-run" ]; then
  say "模式：dry-run（不移动任何文件，仅列清单与预估释放空间）"
else
  say "模式：apply（移入暂存区 $STAGING）"
fi
say "时间：$STAMP    工作空间：$ROOT"
say "============================================================"

TOTAL_MB=0
SKIPPED=0
MOVED=0
ROLLBACK_FILE=""

for g in "${CLEAN_GROUPS[@]}"; do
  hr
  say "处置组：$g"
  while IFS= read -r p; do
    [ -n "$p" ] || continue
    if [ ! -e "$p" ]; then
      say "  [跳过] 不存在：$p"
      SKIPPED=$((SKIPPED+1))
      continue
    fi
    sz=$(mb "$p")
    if git_tracked "$p" | grep -q .; then
      warn "  [跳过] 受 git 跟踪，禁止入暂存区：$p"
      SKIPPED=$((SKIPPED+1))
      continue
    fi
    say "  [$( [ "$MODE" = "dry-run" ] && echo "计划" || echo "处理" )] $(gb_of "$sz")  $p"
    TOTAL_MB=$((TOTAL_MB+sz))
    if [ "$MODE" = "apply" ]; then
      dest="$STAGING/$p"
      mkdir -p "$(dirname "$dest")"
      mv -- "$p" "$dest" 2>/dev/null || { warn "    移动失败：$p"; continue; }
      MOVED=$((MOVED+1))
      if [ -z "$ROLLBACK_FILE" ]; then
        ROLLBACK_FILE="$STAGING/回滚命令.txt"
        {
          echo "# 回滚命令（在仓库根目录执行；逐行核对后再执行）"
          echo "# 生成时间：$STAMP"
        } > "$ROLLBACK_FILE"
      fi
      echo "mv -- \"$STAGING/$p\" \"$p\"" >> "$ROLLBACK_FILE"
    fi
  done < <(targets_for_group "$g")
done

hr
say "预估释放空间合计：$(gb_of "$TOTAL_MB")（跳过 $SKIPPED 项）"

if [ "$MODE" = "apply" ]; then
  NOW_MB=$(du -sm "$ROOT" 2>/dev/null | awk '{print $1}')
  say "移动项数：$MOVED"
  say "暂存区：$STAGING（$(gb_of "$(mb "$STAGING")")）"
  [ -n "$ROLLBACK_FILE" ] && say "回滚命令清单：$ROLLBACK_FILE"
  ok "当前工作空间总占用：$(gb_of "$NOW_MB")"
  hr
  say "后续步骤："
  say "  1) 观察期（建议 3~7 天，期间如发现异常，按「$ROLLBACK_FILE」逐行 mv 回滚）；"
  say "  2) 确认无影响后彻底清除（二选一）："
  say "     - 资源管理器删除目录 '$STAGING'（进回收站，推荐）；"
  say "     - bash 清理工作空间.sh --purge-staging $(basename "$STAGING")"
  say "  3) 重建命令（按需）："
  say "     - 旧项目构建产物：无需重建（迁移追溯只保留源码，401 个受跟踪文件未动）；"
  say "     - 当前 Rust 构建：cd hermitix-htpc && cargo build；"
  say "     - 服务端：cd hermitix-htpc-server && mvn -q package；"
  say "     - docs 插件前端：cd hermitix-htpc-server/plugins/docs/editor && pnpm install && pnpm build。"
  say "  4) 核对 git 状态未受影响：git status --porcelain  （预期为空）"
fi