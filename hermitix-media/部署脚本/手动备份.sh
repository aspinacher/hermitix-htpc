#!/bin/bash
# 手动备份 MySQL 媒体库
set -euo pipefail
TS=$(date +%Y%m%d_%H%M%S)
OUT="${1:-hermitix_media_$TS.sql}"
docker compose -f "$(dirname "$0")/../部署配置/容器编排.yml" exec -T mysql \
  mysqldump -uhermit -phermit --single-transaction --routines hermitix_media > "$OUT"
echo "备份完成: $OUT"