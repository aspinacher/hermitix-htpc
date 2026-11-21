#!/usr/bin/env bash
# vision v2 全链 API 冒烟（自建冒烟用户，不改真实数据；清场仅删冒烟库）
set -u
BASE=http://127.0.0.1:18080
U=smoke_vz_$(date +%s)
P=Smoke_Pass_1
J='Content-Type: application/json'
PASS=0; FAIL=0
chk() { # chk <名> <条件返回json>
  if echo "$2" | grep -q '"code":"ok"\|"code": "ok"'; then echo "PASS: $1"; PASS=$((PASS+1));
  else echo "FAIL: $1 -> $2"; FAIL=$((FAIL+1)); fi
}
step() { echo; echo "== $1 =="; }

step '1 register+login'
curl -s -X POST $BASE/api/auth/register -H "$J" -d "{\"username\":\"$U\",\"password\":\"$P\"}" >/dev/null
LOGIN=$(curl -s -X POST $BASE/api/auth/login -H "$J" -d "{\"username\":\"$U\",\"password\":\"$P\"}")
TOKEN=$(echo "$LOGIN" | python -c "import sys,json;d=json.load(sys.stdin);print(d['data'].get('access') or d['data'].get('accessToken') or '')" 2>/dev/null)
if [ -z "$TOKEN" ]; then echo "FAIL: login -> $LOGIN"; exit 1; fi
echo "PASS: login"
AUTH="Authorization: Bearer $TOKEN"

step '2 galleries'
R=$(curl -s $BASE/api/vision/galleries -H "$AUTH"); chk 'galleries 列表' "$R"
R=$(curl -s -X POST $BASE/api/vision/galleries -H "$AUTH" -H "$J" -d '{"name":"冒烟图库"}'); chk '建图库' "$R"
GID=$(echo "$R" | python -c "import sys,json;print(json.load(sys.stdin)['data']['id'])")

step '3 category'
R=$(curl -s -X POST $BASE/api/vision/gallery/$GID/categories -H "$AUTH" -H "$J" -d '{"name":"冒烟分类"}'); chk '建分类' "$R"
CAT=$(echo "$R" | python -c "import sys,json;print(json.load(sys.stdin)['data']['id'])")
R=$(curl -s $BASE/api/vision/gallery/$GID/categories -H "$AUTH"); chk '分类列表(前缀计数)' "$R"

step '4 upload'
python -c "import struct,zlib,sys;
def chunk(t,d):
    c=t+d
    return struct.pack('>I',len(d))+c+struct.pack('>I',zlib.crc32(c))
png=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',1,1,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(b'\x00\xff\x00\x00'))+chunk(b'IEND',b'')
sys.stdout.buffer.write(png)" > .tmp/smoke.png
R=$(curl -s -X POST "$BASE/api/vision/upload?filename=smoke.png&galleryId=$GID" -H "$AUTH" --data-binary @.tmp/smoke.png)
chk '上传(带图库)' "$R"
PID=$(echo "$R" | python -c "import sys,json;print(json.load(sys.stdin)['data']['id'])")

step '5 timeline 作用域'
R=$(curl -s "$BASE/api/vision/photos?galleryId=$GID&limit=10" -H "$AUTH"); chk '时间线(图库作用域)' "$R"

step '6 tags 一图多打'
R=$(curl -s -X POST $BASE/api/vision/photo/$PID/tags -H "$AUTH" -H "$J" -d '{"names":["smokeA","smokeB"]}'); chk '一图多打' "$R"
R=$(curl -s $BASE/api/vision/gallery/$GID/tags -H "$AUTH"); chk '标签列表' "$R"
TID=$(echo "$R" | python -c "import sys,json;print(json.load(sys.stdin)['data'][0]['id'])")
R=$(curl -s "$BASE/api/vision/photos?galleryId=$GID&tagId=$TID&limit=10" -H "$AUTH"); chk 'tagId 筛选' "$R"

step '7 move 到分类/回根'
R=$(curl -s -X POST $BASE/api/vision/photo/$PID/move -H "$AUTH" -H "$J" -d "{\"categoryId\":\"$CAT\"}"); chk '移动到分类' "$R"
R=$(curl -s -X POST $BASE/api/vision/photo/$PID/move -H "$AUTH" -H "$J" -d '{}'); chk '移回图库根' "$R"

step '8 清场（删库保留文件 deleteFiles 缺省 false）'
R=$(curl -s -X DELETE $BASE/api/vision/gallery/$GID -H "$AUTH"); chk '删冒烟图库(保留文件)' "$R"

echo
echo "SMOKE RESULT: PASS=$PASS FAIL=$FAIL"
[ $FAIL -eq 0 ] && echo SMOKE_ALL_OK || exit 1
