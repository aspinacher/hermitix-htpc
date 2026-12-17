#!/usr/bin/env bash
# Deploy the freshly built htpc server jar on dev01, reusing the running
# hermitix-run infrastructure (mysql / redis / rustfs) and the locally cached
# eclipse-temurin image -> **no image pull** (the dev01 proxy allowlist is narrow).
#
# Usage:
#   scp -r dist scripts/deploy-dev01-jar.sh root@10.110.120.10:/opt/hermitix-server/
#   ssh root@10.110.120.10 'bash /opt/hermitix-server/scripts/deploy-dev01-jar.sh'
set -euo pipefail

cd "$(dirname "$0")/.."

CONTAINER=hermitix-htpc-latest
HOST_PORT="${HOST_PORT:-18082}"
NETWORK="${NETWORK:-hermitix-run_default}"
MYSQL_HOST="${MYSQL_HOST:-mysql}"
REDIS_HOST="${REDIS_HOST:-redis}"
RUSTFS_HOST="${RUSTFS_HOST:-rustfs}"
# S3 **客户端可达**公网端点（公开仓不硬编码内网地址 -> 显式传入）。
RUSTFS_PUBLIC="${RUSTFS_PUBLIC:?set RUSTFS_PUBLIC to the client-reachable S3 endpoint, e.g. http://<host>:19000}"

if [ ! -f dist/app.jar ]; then
  echo "dist/app.jar missing -> run scripts/build.ps1 first" >&2
  exit 1
fi

# application.yml must live inside the read-only dist mount (a second bind mount cannot
# create a mountpoint under a read-only root) -> copy it into the build context first.
cp application.yml dist/application.yml

echo "== replacing container $CONTAINER (host port $HOST_PORT) =="
docker rm -f "$CONTAINER" >/dev/null 2>&1 || true

# 2026-12-16 tz 修复：连接会话时区强制 +08:00——rooms.last_heartbeat_at 被 INSERT 参数（驱动按 +8 渲染）
# 与 touchHeartbeat 的 CURRENT_TIMESTAMP（服务器会话钟，默认 UTC）两路写入，reapStale 的 cutoff 又是 +8 参数，
# 三方错位导致心跳后的新房间被误判过期回收。forceConnectionTimeZoneToSession 让会话钟与参数渲染同为 +8。
JDBC="jdbc:mysql://${MYSQL_HOST}:3306/hermitix_server?useUnicode=true&characterEncoding=utf8&serverTimezone=Asia/Shanghai&connectionTimeZone=Asia/Shanghai&forceConnectionTimeZoneToSession=true&sslMode=PREFERRED&allowPublicKeyRetrieval=true&rewriteBatchedStatements=true"
S3_ENDPOINT="http://${RUSTFS_HOST}:9000"

# 第262轮·宿主重启后 app 未自恢复：compose 里的 mysql/redis/rustfs 都有 restart: unless-stopped，
# 唯独 app 容器没有，重启后一直停在 Exited。补 --restart unless-stopped。
# 第261轮·实测 bug：presign 域名写死 127.0.0.1 导致局域网内其他机器打不开
# 音乐/书籍/图片原图。根因：env 映射规则是 点/横线→下划线大写，只有 media 注入
# 了 PLUGINS_MEDIA_PLUGIN_S3_PUBLIC_ENDPOINT，其余插件全落到 application.yml
# 里的 http://127.0.0.1:19000 默认值。修：凡有 s3 配置段的插件统一注入。
docker run -d --restart unless-stopped --name "${CONTAINER}" --network "${NETWORK}" -p "${HOST_PORT}:8080" -e HERMIT_PORT=8080 -e HERMIT_PLUGINS_DIR=/app/plugins -e HERMITIX_TMP_DIR=/tmpdata -e PLUGINS_DATA_PLUGIN_JDBC_USERNAME=hermitix -e PLUGINS_DATA_PLUGIN_JDBC_PASSWORD=hermitix -e "PLUGINS_DATA_PLUGIN_JDBC_URL=${JDBC}" -e "PLUGINS_MEDIA_PLUGIN_S3_ENDPOINT=${S3_ENDPOINT}" -e "PLUGINS_MEDIA_PLUGIN_S3_PUBLIC_ENDPOINT=${RUSTFS_PUBLIC}" -e "PLUGINS_MUSIC_PLUGIN_S3_PUBLIC_ENDPOINT=${RUSTFS_PUBLIC}" -e "PLUGINS_VISION_PLUGIN_S3_PUBLIC_ENDPOINT=${RUSTFS_PUBLIC}" -e "PLUGINS_BOOK_PLUGIN_S3_PUBLIC_ENDPOINT=${RUSTFS_PUBLIC}" -e "PLUGINS_DOCS_PLUGIN_S3_PUBLIC_ENDPOINT=${RUSTFS_PUBLIC}" -e "PLUGINS_LEARN_PLUGIN_S3_PUBLIC_ENDPOINT=${RUSTFS_PUBLIC}" -e "PLUGINS_LOBBY_PLUGIN_S3_ENDPOINT=${S3_ENDPOINT}" -e "PLUGINS_LOBBY_PLUGIN_S3_PUBLIC_ENDPOINT=${RUSTFS_PUBLIC}" -e "PLUGINS_CACHE_PLUGIN_REDIS_HOST=${REDIS_HOST}" -e PLUGINS_DISCOVERY_PLUGIN_ENABLED=false -v "$(pwd)/dist:/app:ro" eclipse-temurin:25-jre-alpine java -XX:MaxRAMPercentage=75 -Dhermitix.config=/app/application.yml -jar /app/app.jar

echo "== waiting for health =="
for _ in $(seq 1 40); do
  code=$(curl -s -m 3 -o /dev/null -w '%{http_code}' "http://127.0.0.1:${HOST_PORT}/health" || true)
  if [ "$code" = "200" ]; then
    echo "HEALTH_OK http://127.0.0.1:${HOST_PORT}/health"
    # 第231轮：幂等重放静态 ffmpeg（路径 B）。容器重建会丢 docker cp 产物，
    # 包存宿主 ffmpeg-static/，装过则跳过；海报/转码/章节探测三条链依赖它。
    if [ -f scripts/ffmpeg-b3.sh ]; then
      bash scripts/ffmpeg-b3.sh "$CONTAINER" || echo "WARN: ffmpeg replay failed (poster/transcode will degrade)"
    fi
    # 第281轮：镜像治理（用户全局要求 2026-12-17：发版只保留最新版镜像，旧版及时删除）。
    # 部署成功后自动清理旧镜像（在用镜像+每仓库最新保护）；失败仅告警不影响部署结果。
    if [ -f /opt/hermitix-server/scripts/image-cleanup.sh ]; then
      bash /opt/hermitix-server/scripts/image-cleanup.sh >/tmp/image-cleanup-last.log 2>&1 \
        && echo "IMAGE_CLEANUP_OK" || echo "WARN: image cleanup failed (non-fatal, see /tmp/image-cleanup-last.log)"
    fi
    # 第284轮：功能门禁（用户口径 2026-12-18「自动化测试验证后再交付」；283 部署教训——MySQL 未就绪时
    # data-plugin 连接池初始化失败、宿主继续、全 API 404 而 health 仍 200 假绿）。
    # 门禁=登录端点 200 + 受保护路由已注册（404=未注册=失败）；失败自愈重启一次，再失败 exit 1（禁止坏态交付）。
    gate_login() {
      curl -s -o /dev/null -w '%{http_code}' -X POST "http://127.0.0.1:${HOST_PORT}/api/auth/login" \
        -H 'Content-Type: application/json' -d '{"username":"aspinacher","password":"password"}' || true
    }
    gate_code=$(gate_login)
    if [ "$gate_code" != "200" ]; then
      echo "API gate failed (login=$gate_code); self-heal: restart once" >&2
      docker restart "$CONTAINER" >/dev/null 2>&1 || true
      for _ in $(seq 1 30); do
        sleep 3
        gate_code=$(gate_login)
        [ "$gate_code" = "200" ] && break
      done
    fi
    if [ "$gate_code" != "200" ]; then
      echo "FATAL: API gate failed after self-heal (login=$gate_code)——部署坏态，禁止交付" >&2
      exit 1
    fi
    for rp in /api/media /api/books /api/vision/albums; do
      rc=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:${HOST_PORT}$rp" || true)
      case "$rc" in
        200|401|403) ;;
        *) echo "FATAL: route $rp unregistered (http=$rc)——插件未装载，禁止交付" >&2; exit 1 ;;
      esac
    done
    echo "API_GATE_OK (login=200, routes registered)"
    exit 0
  fi
  sleep 3
done

echo "health not ready; last 30 log lines:" >&2
docker logs --tail 30 "${CONTAINER}" >&2 || true
exit 1
