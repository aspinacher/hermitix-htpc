#!/bin/bash
# image-cleanup.sh — 镜像治理（用户全局要求 2026-12-17：发版只保留最新版镜像，旧版及时删除）
# 安全规则：①被任何容器（运行/停止）引用的镜像永不删 ②多 tag 仓库保留最新 tag（CreatedAt 比较）
# ③按 repo:tag 解标删除 ④解标后 dangling 由 prune 收尾 ⑤单 tag 仓库自动不动
# 用法：bash image-cleanup.sh [--dry-run]
set -uo pipefail
DRY=0; [ "${1:-}" = "--dry-run" ] && DRY=1
IN_USE=$(docker ps -aq | xargs -r docker inspect --format '{{.Image}}' | sort -u | tr '\n' ' ')
DEL=$(docker images --no-trunc --format '{{.Repository}}	{{.Tag}}	{{.ID}}	{{.CreatedAt}}' | awk -F'	' -v inuse="$IN_USE" '
  {
    repo=$1; tag=$2; id=$3; created=$4;
    if (!(repo in newest) || created > newest[repo]) newest[repo]=tag;
    iu=0; n=split(inuse, arr, " ");
    for (j=1; j<=n; j++) if (arr[j]==id) { iu=1; break }
    tl[repo]=tl[repo] tag "\n"; used[repo SUBSEP tag]=iu;
  }
  END {
    for (repo in tl) {
      n=split(tl[repo], t, "\n");
      for (i=1; i<=n; i++) {
        if (t[i]=="") continue;
        if (used[repo SUBSEP t[i]]==1) continue;
        if (t[i]==newest[repo]) continue;
        print repo ":" t[i];
      }
    }
  }' | sort)
CNT=$(printf '%s
' "$DEL" | sed '/^$/d' | wc -l)
echo "== mode: $([ $DRY -eq 1 ] && echo DRY-RUN || echo REAL) · to_delete=$CNT =="
printf '%s
' "$DEL" | sed '/^$/d'
if [ $DRY -eq 1 ]; then exit 0; fi
FAIL=0
for tag in $DEL; do
  [ -z "$tag" ] && continue
  docker rmi "$tag" >/dev/null 2>&1 || { echo "skip(fail): $tag"; FAIL=1; }
done
docker image prune -f >/dev/null 2>&1 || true
echo "== after =="
docker images -q | sort -u | wc -l
docker system df | grep '^Images'
exit $FAIL
