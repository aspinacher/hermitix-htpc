# 门3 全套核验（T-17）：16 插件关键端点批量真跑，PASS/FAIL 汇总
# 用法：BASE=http://... GATE3_USER=u GATE3_PASS=p bash scripts/gate3.sh
# 依赖：curl + python3；核验账号需 admin 角色（audit:read）
#!/bin/bash
# 门3 全套核验（T-17）：16 插件关键端点批量真跑，PASS/FAIL 汇总
BASE="${BASE:-http://127.0.0.1:18080}"
GATE3_USER="${GATE3_USER:-musictest}"
GATE3_PASS="${GATE3_PASS:-Music#2026pass}"
LOG="${LOGDIR:-.tmp/gate3}/gate3.log"
PASS=0; FAIL=0
check() { # name expected_code actual_code
  local name="$1" expect="$2" actual="$3"
  if [ "$actual" = "$expect" ]; then PASS=$((PASS+1)); echo "PASS $name ($actual)" >> "$LOG";
  else FAIL=$((FAIL+1)); echo "FAIL $name (expect $expect got $actual)" >> "$LOG"; fi
}
echo "=== gate3 start $(date '+%F %T') ===" > "$LOG"

# 登录
TOKEN=$(curl -s -X POST $BASE/api/auth/login -H 'Content-Type: application/json'   -d "{\"username\":\"$GATE3_USER\",\"password\":\"$GATE3_PASS\"}"   | python -c "import sys,json; print(json.load(sys.stdin)['data']['access'])")
check "auth.login" 200 $([ -n "$TOKEN" ] && echo 200 || echo 000)

H="Authorization: Bearer $TOKEN"
code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }

# 基座
check "health"       200 $(code $BASE/health)
check "plugins"      200 $(code $BASE/plugins)
check "routes"       200 $(code $BASE/routes)
check "metrics"      200 $(code $BASE/metrics)
check "console"      200 $(code $BASE/console/)
check "auth.me"      200 $(code $BASE/api/auth/me -H "$H")

# music
check "music.scan"    200 $(code -X POST $BASE/api/music/scan -H "$H")
check "music.artists" 200 $(code $BASE/api/music/artists -H "$H")
check "music.tracks" 200 $(code "$BASE/api/music/tracks?limit=20" -H "$H")
MID=$(curl -s "$BASE/api/music/tracks?limit=20" -H "$H" | python -c "import sys,json; d=json.load(sys.stdin)['data']['items']; print(d[0]['id'] if d else '')")
check "music.stream"  200 $(code $BASE/api/music/track/$MID/stream -H "$H")
check "music.favorites" 200 $(code $BASE/api/music/favorites -H "$H")

# vision
check "vision.scan"   200 $(code -X POST $BASE/api/vision/scan -H "$H")
check "vision.dates"  200 $(code $BASE/api/vision/dates -H "$H")
check "vision.timeline" 200 $(code "$BASE/api/vision/photos?limit=10" -H "$H")
VID=$(curl -s "$BASE/api/vision/photos?limit=10" -H "$H" | python -c "import sys,json; d=json.load(sys.stdin)['data']['items']; print(d[0]['id'] if d else '')")
check "vision.thumb"  200 $(code $BASE/api/vision/photo/$VID/thumb -H "$H")
check "vision.albums" 200 $(code $BASE/api/vision/albums -H "$H")

# book
check "book.shelf"    200 $(code "$BASE/api/books?limit=20" -H "$H")
BID=$(curl -s "$BASE/api/books?limit=20" -H "$H" | python -c "import sys,json; d=json.load(sys.stdin)['data']['items']; print(d[0]['id'] if d else '')")
check "book.read"     200 $(code $BASE/api/books/$BID/read -H "$H")
check "book.progress" 200 $(code $BASE/api/books/$BID/progress -H "$H")

# learn
check "learn.decks"   200 $(code $BASE/api/learn/decks -H "$H")
check "learn.review"  200 $(code $BASE/api/learn/review -H "$H")
check "learn.stats"   200 $(code "$BASE/api/learn/stats?days=7" -H "$H")

# docs
check "docs.search"   200 $(code "$BASE/api/docs?limit=20" -H "$H")
check "docs.tags"     200 $(code $BASE/api/docs/tags -H "$H")
DID=$(curl -s "$BASE/api/docs?limit=20" -H "$H" | python -c "import sys,json; d=json.load(sys.stdin)['data']['items']; print(d[0]['id'] if d else '')")
check "docs.preview"  200 $(code $BASE/api/docs/$DID/preview -H "$H")

# lobby（核心同步/模板）
check "lobby.templates" 200 $(code $BASE/api/emulators/templates -H "$H")
check "lobby.admin.games"   200 $(code "$BASE/api/admin/games?limit=5" -H "$H")

# media
check "media.discover" 200 $(code $BASE/api/discover)

# audit
check "audit.events"  200 $(code "$BASE/api/audit/events?page=1&size=5" -H "$H")

# 未授权保护抽查
check "guard.music.401" 401 $(code $BASE/api/music/artists)
check "guard.docs.401"  401 $(code $BASE/api/docs)
check "guard.learn.401" 401 $(code $BASE/api/learn/decks)

echo "=== gate3 summary: PASS=$PASS FAIL=$FAIL ===" >> "$LOG"
echo "PASS=$PASS FAIL=$FAIL"
[ "$FAIL" = "0" ]