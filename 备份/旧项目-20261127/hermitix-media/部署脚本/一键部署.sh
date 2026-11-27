#!/bin/bash
# 一键部署：启动依赖容器 -> 构建服务端 -> 启动
set -euo pipefail
cd "$(dirname "$0")/.."

echo "[1/3] 启动依赖（RustFS 对象存储 / MySQL / Redis）"
docker compose -f 部署配置/容器编排.yml up -d

echo "[2/3] 构建服务端"
(cd server && mvn -B -q clean package -DskipTests)

echo "[3/3] 启动服务端（Ctrl+C 退出）"
java -jar server/target/hermitix-media-server.jar