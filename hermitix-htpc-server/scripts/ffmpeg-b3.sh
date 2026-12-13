#!/bin/bash
# ffmpeg-b3.sh — 第231轮：幂等重放静态 ffmpeg（路径 B，用户拍板）。
# 容器重建后 docker cp 产物会丢 → 二进制包存宿主 /opt/hermitix-server/ffmpeg-static/
# （musl 静态树含 345 个 .so 依赖），每次部署后本脚本幂等重放 wrapper；已装则跳过。
# 用法：bash ffmpeg-b3.sh [容器名]；由 deploy-dev01-jar.sh 自动调用。
set -e

C="${1:-hermitix-htpc-latest}"
HOST_DIR=/opt/hermitix-server/ffmpeg-static
PACK="$HOST_DIR/ffmpeg-musl.tar.gz"

# 1) 幂等：已装且可执行则跳过
if docker exec "$C" sh -c "command -v ffmpeg >/dev/null 2>&1 && ffmpeg -version >/dev/null 2>&1"; then
  echo "ffmpeg already works in $C — skip replay"
  exit 0
fi

# 2) 宿主无备份才现取（apk fetch --recursive）
if [ ! -f "$PACK" ]; then
  echo "host pack missing, building from apk fetch..."
  mkdir -p "$HOST_DIR"
  docker exec "$C" sh -c "rm -rf /tmp/ffpk && mkdir -p /tmp/ffpk && cd /tmp/ffpk && apk fetch --no-cache --recursive ffmpeg" >/dev/null 2>&1 || true
  docker exec "$C" sh -c "mkdir -p /opt/ffx && cd /tmp/ffpk && for f in *.apk; do tar -xf $Q$f$Q -C /opt/ffx 2>/dev/null || echo $Q SKIP $f$Q; done"
  docker exec "$C" sh -c "cd / && tar czf - opt/ffx" > "$PACK"
  echo "pack built: $(stat -c %s "$PACK") bytes"
fi

# 3) 解包 + wrapper（每次重建后重放）
docker cp "$PACK" "$C:/tmp/ffmpeg-musl.tar.gz"
docker exec "$C" sh -c "rm -rf /opt/ffx && mkdir -p /opt/ffx && tar xzf /tmp/ffmpeg-musl.tar.gz -C /opt/ffx && rm -f /tmp/ffmpeg-musl.tar.gz"
docker exec "$C" sh -c 'printf "#!/bin/sh\nexport LD_LIBRARY_PATH=/opt/ffx/opt/ffx/usr/lib:/opt/ffx/opt/ffx/usr/lib/pulseaudio:$LD_LIBRARY_PATH\nexec /opt/ffx/opt/ffx/usr/bin/ffmpeg \"\$@\"\n" > /usr/local/bin/ffmpeg && chmod +x /usr/local/bin/ffmpeg'
docker exec "$C" sh -c 'printf "#!/bin/sh\nexport LD_LIBRARY_PATH=/opt/ffx/opt/ffx/usr/lib:/opt/ffx/opt/ffx/usr/lib/pulseaudio:$LD_LIBRARY_PATH\nexec /opt/ffx/opt/ffx/usr/bin/ffprobe \"\$@\"\n" > /usr/local/bin/ffprobe && chmod +x /usr/local/bin/ffprobe'

# 4) 验证
docker exec "$C" sh -c "ffmpeg -version | head -1 && ffprobe -version | head -1"
echo "ffmpeg replay OK"
