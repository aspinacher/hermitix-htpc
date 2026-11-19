#!/bin/bash
# 生成可分发安装包（服务端 jar + 编排文件 + 客户端源码）
set -euo pipefail
cd "$(dirname "$0")/.."
(cd server && mvn -B -q clean package -DskipTests)

DIST=dist
rm -rf "$DIST"
mkdir -p "$DIST"
cp server/target/hermitix-media-server.jar "$DIST/"
cp -r 部署配置 "$DIST/"
cp -r client "$DIST/"
cp README.md "$DIST/" 2>/dev/null || true

tar -czf hermitix-media-install.tar.gz "$DIST"
rm -rf "$DIST"
echo "安装包已生成: hermitix-media-install.tar.gz ($(du -h hermitix-media-install.tar.gz | cut -f1))"