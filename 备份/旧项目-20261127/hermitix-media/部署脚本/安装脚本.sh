#!/bin/bash
# 安装/初始化：拉取依赖容器、构建服务端、编译 Windows 客户端
set -euo pipefail
cd "$(dirname "$0")/.."

command -v docker >/dev/null || { echo "缺少 docker"; exit 1; }
command -v mvn >/dev/null || { echo "缺少 maven（需要 JDK 25）"; exit 1; }
command -v cargo >/dev/null || { echo "缺少 cargo（Rust 工具链）"; exit 1; }

docker compose -f 部署配置/容器编排.yml up -d
(cd server && mvn -B -q clean package -DskipTests)
(cd client/desktop/pc-windows && cargo check)
echo "安装完成。启动服务端: java -jar server/target/hermitix-media-server.jar"