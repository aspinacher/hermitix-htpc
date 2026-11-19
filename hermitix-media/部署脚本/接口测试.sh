#!/bin/bash
# 冒烟测试：核心接口连通性
set -uo pipefail
BASE=${1:-http://localhost:8080}

echo "== 服务发现 =="
curl -s "$BASE/api/discover"; echo

echo "== 扫码配对（生成二维码内容） =="
curl -s -X POST "$BASE/api/auth/pair"; echo

echo "== 媒体列表 =="
curl -s "$BASE/api/media?page=1&size=5"; echo

echo "== 分类列表 =="
curl -s "$BASE/api/categories"; echo

echo "== 健康检查 =="
curl -s "$BASE/api/health"; echo