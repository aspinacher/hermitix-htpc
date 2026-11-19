#!/bin/bash
# 每日自动备份 MySQL 媒体库，保留 7 天（放入定时任务使用）
set -euo pipefail
DIR="$(cd "$(dirname "$0")/../backups" && pwd 2>/dev/null || echo "$(dirname "$0")/../backups")"
mkdir -p "$DIR"
KEEP_DAYS=7

docker compose -f "$(dirname "$0")/../部署配置/容器编排.yml" exec -T mysql \
  mysqldump -uhermit -phermit --single-transaction --routines hermitix_media \
  > "$DIR/hermitix_media_$(date +%Y%m%d).sql"

find "$DIR" -name 'hermitix_media_*.sql' -mtime "+$KEEP_DAYS" -delete
echo "备份完成: $DIR/hermitix_media_$(date +%Y%m%d).sql（保留 ${KEEP_DAYS} 天）"