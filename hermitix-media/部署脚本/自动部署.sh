#!/bin/bash
# 启动依赖容器
set -euo pipefail
cd "$(dirname "$0")/.."
docker compose -f 部署配置/容器编排.yml up -d
docker compose -f 部署配置/容器编排.yml ps