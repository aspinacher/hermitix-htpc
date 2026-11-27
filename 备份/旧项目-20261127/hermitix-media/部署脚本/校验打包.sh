#!/bin/bash
# 校验安装包完整性
set -euo pipefail
cd "$(dirname "$0")/.."
tar -tzf hermitix-media-install.tar.gz | head -50
echo "---"
tar -tzf hermitix-media-install.tar.gz | wc -l