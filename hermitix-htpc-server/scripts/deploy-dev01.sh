#!/usr/bin/env bash
# Deploy the server stack on dev01 (10.110.120.10), resolving a working image source per service.
#
# Usage (from the repo root, after `scripts/build.ps1` produced dist/):
#   scp -r dist Dockerfile docker-compose.yml application.yml scripts/deploy-dev01.sh \
#       root@10.110.120.10:/opt/hermitix-server/
#   ssh root@10.110.120.10 'bash /opt/hermitix-server/scripts/deploy-dev01.sh'
#
# Why per-service resolution: the dev01 network cannot reach registry-1.docker.io and the
# accelerator carries an allowlist, so neither one global prefix nor one fixed tag serves
# every image. Each service gets a candidate list; the first reachable candidate wins and is
# written into .env (environment-specific, not tracked in git).
set -euo pipefail

cd "$(dirname "$0")/.."

# Only the accelerator that answered a probe is used; direct docker.io is kept last as a fallback.
PREFIXES=("docker.m.daocloud.io/" "")
PROBE_TIMEOUT=20

CANDIDATES_MYSQL=("library/mysql:8.4" "library/mysql:8.0" "library/mysql:8")
CANDIDATES_REDIS=("library/redis:7-alpine" "library/redis:7" "library/redis:8-alpine" "library/redis:alpine")
CANDIDATES_RUSTFS=("rustfs/rustfs:latest" "rustfs/rustfs:1.0.0-alpha.54")
CANDIDATES_MC=("minio/mc:latest" "minio/mc:RELEASE.2024-01-16T16-07-38Z")
CANDIDATES_BASE=("library/eclipse-temurin:25-jre-noble" "library/eclipse-temurin:25-jre" "library/amazoncorretto:25-alpine-jre" "library/openjdk:25-jdk-slim" "library/openjdk:21-jdk-slim")

probe() {
  local prefix="$1" image="$2"
  if [ -z "$prefix" ]; then
    timeout "$PROBE_TIMEOUT" docker manifest inspect "$image" >/dev/null 2>&1
  else
    timeout "$PROBE_TIMEOUT" docker manifest inspect "${prefix}${image}" >/dev/null 2>&1
  fi
}

resolve_one() {
  local candidate prefix
  for candidate in "$@"; do
    for prefix in "${PREFIXES[@]}"; do
      if probe "$prefix" "$candidate"; then
        echo "${prefix}${candidate}"
        return 0
      fi
    done
  done
  return 1
}

echo "== resolving image sources =="
: > .env
resolve_one "${CANDIDATES_MYSQL[@]}" > /tmp/mysql.image || { echo "no source for MYSQL_IMAGE" >&2; exit 1; }
resolve_one "${CANDIDATES_REDIS[@]}" > /tmp/redis.image || { echo "no source for REDIS_IMAGE" >&2; exit 1; }
resolve_one "${CANDIDATES_RUSTFS[@]}" > /tmp/rustfs.image || { echo "no source for RUSTFS_IMAGE" >&2; exit 1; }
resolve_one "${CANDIDATES_MC[@]}" > /tmp/mc.image || { echo "no source for MC_IMAGE" >&2; exit 1; }
resolve_one "${CANDIDATES_BASE[@]}" > /tmp/base.image || { echo "no source for BASE_IMAGE" >&2; exit 1; }

{
  printf 'MYSQL_IMAGE=%s\n' "$(cat /tmp/mysql.image)"
  printf 'REDIS_IMAGE=%s\n' "$(cat /tmp/redis.image)"
  printf 'RUSTFS_IMAGE=%s\n' "$(cat /tmp/rustfs.image)"
  printf 'MC_IMAGE=%s\n' "$(cat /tmp/mc.image)"
  printf 'BASE_IMAGE=%s\n' "$(cat /tmp/base.image)"
} >> .env

echo "== .env =="
cat .env

echo "== docker compose up -d =="
docker compose up -d

echo "== status =="
docker compose ps
