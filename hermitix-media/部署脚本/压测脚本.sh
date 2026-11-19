#!/bin/bash
# 简单压测：并发请求发现接口与媒体列表
BASE=${1:-http://localhost:8080}
command -v ab >/dev/null || { echo "缺少 apache bench (ab)"; exit 1; }

echo "== /api/discover 500 请求 / 20 并发 =="
ab -n 500 -c 20 "$BASE/api/discover"

echo "== /api/media?page=1&size=20 500 请求 / 20 并发 =="
ab -n 500 -c 20 "$BASE/api/media?page=1&size=20"