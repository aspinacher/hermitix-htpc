#!/bin/bash
# 服务端 Docker 镜像构建（E10-T03）
set -e
VERSION=${1:-0.1.0}
echo "=== Building hermitix-lobby Server Docker image v$VERSION ==="
docker build -t hermitix-lobby-server:$VERSION -t hermitix-lobby-server:latest -f server/Dockerfile .
echo "Docker image: hermitix-lobby-server:$VERSION"
echo "=== Server Package Done ==="