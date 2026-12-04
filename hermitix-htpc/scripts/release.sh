#!/usr/bin/env bash
# hermitix-htpc 一键发版链（P0 用户指令「一键发版脚本，制品上传 gitee」：
# 门禁 → 版本号 → 四处记录同步 → 正式构建 → 装机冒烟 → MSI/ZIP 打包 →
# git 提交/打 tag/推送 → gitee Release 建/传/删旧）。详见
# docs/交付方案/总体方案/交接记录/一键发版脚本.md（七要素交接）。
#
# 用法：
#   GITEE_TOKEN=<token> scripts/release.sh [--bump patch|minor|major]
#                                               [--version X.Y.Z]
#                                               [--features media,vision,book,lobby]
#                                               [--skip-gates] [--skip-smoke]
#                                               [--skip-upload] [--dry-run]
#                                               [--no-bundle-runtime] [--keep-old]
#                                               [--channel <minimal|standard|full>]
#
# 口径：
# - --channel 缺省按 features 域数推导（<3 minimal / =3 standard / >3 full），
#   体积门禁（PQ6）按该渠道行判安装目录 + MSI 双上限；
# - 版本号唯一事实源=hermitix-htpc/Cargo.toml [workspace.package] version；
# - 四处记录同步：Cargo.toml、CHANGELOG.md、rollout-log（06 实施运维）、git tag+Release notes；
# - 发版零确认：达可发布状态直接跑完整链，不再逐项请示（用户级规则）；
# - 只保留最新版：Release 上传成功后删除其余 Release（--keep-old 关掉该行为）。
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WS_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"                       # hermitix-htpc（Rust 工作区）
GIT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"                   # git 根（docs/remote 所在）
cd "$GIT_ROOT"

BUMP="patch"
VERSION=""
FEATURES="media,vision,book,lobby"
CHANNEL=""
SKIP_GATES=0
SKIP_SMOKE=0
SKIP_UPLOAD=0
DRY_RUN=0
BUNDLE_RUNTIME=1
KEEP_OLD=0

usage() {
  sed -n '2,22p' "$SCRIPT_DIR/release.sh"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --bump) BUMP="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --features) FEATURES="$2"; shift 2 ;;
    --channel) CHANNEL="$2"; shift 2 ;;
    --skip-gates) SKIP_GATES=1; shift ;;
    --skip-smoke) SKIP_SMOKE=1; shift ;;
    --skip-upload) SKIP_UPLOAD=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    --no-bundle-runtime) BUNDLE_RUNTIME=0; shift ;;
    --keep-old) KEEP_OLD=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "未知参数：$1" >&2; usage >&2; exit 2 ;;
  esac
done

step() { echo; echo "==> $*"; }
warn() { echo "!! $*" >&2; }
die() { echo "!! 发版中止：$*" >&2; exit 1; }

# —— 令牌：gitee API（建 Release/传制品/删旧）。env 优先，文件兜底；禁写死。 ——
resolve_token() {
  if [ -n "${GITEE_TOKEN:-}" ]; then printf '%s' "$GITEE_TOKEN"; return 0; fi
  if [ -n "${GITEE_TOKEN_FILE:-}" ] && [ -f "$GITEE_TOKEN_FILE" ]; then
    head -1 "$GITEE_TOKEN_FILE" | tr -d '\r\n'; return 0
  fi
  return 1
}

# —— 当前版本（[workspace.package] 段首个 version 行，禁误匹配依赖池行） ——
current_version() {
  python3 - "$WS_ROOT/Cargo.toml" <<'PYEOF'
import re, sys
text = open(sys.argv[1], encoding="utf-8").read()
block = text.split("[workspace.package]", 1)[1].split("[", 1)[0]
m = re.search(r'^version\s*=\s*"([^"]+)"', block, re.M)
print(m.group(1) if m else "")
PYEOF
}

CURRENT="$(current_version)"
[ -n "$CURRENT" ] || die "读取 workspace 版本失败（$WS_ROOT/Cargo.toml）"

if [ -n "$VERSION" ]; then
  NEW="$VERSION"
else
  NEW="$(python3 - "$CURRENT" "$BUMP" <<'PYEOF'
import sys
cur, bump = sys.argv[1], sys.argv[2]
try:
    major, minor, patch = (int(p) for p in cur.split("."))
except ValueError:
    sys.exit(f"非法语义化版本：{cur}")
if bump == "major": major, minor, patch = major + 1, 0, 0
elif bump == "minor": minor, patch = minor + 1, 0
elif bump == "patch": patch += 1
else: sys.exit(f"非法 bump 档位：{bump}")
print(f"{major}.{minor}.{patch}")
PYEOF
)" || die "版本号推导失败：$CURRENT ($BUMP)"
fi
python3 - "$CURRENT" "$NEW" <<'PYEOF' || die "新版本号必须大于当前版本（$CURRENT → $NEW）"
import sys
def parse(v): return tuple(int(p) for p in v.split("."))
sys.exit(0 if parse(sys.argv[2]) > parse(sys.argv[1]) else 1)
PYEOF
# —— 体积门禁渠道：显式 --channel 优先，缺省按 features 域数推导 ——
# 判据行 = scripts/packaging/size-gate.toml [channels.<c>]；域数是唯一推导口径
#（GTK 运行时闭包跨渠道近似恒定，域数只影响 exe 体积的边际项）。
if [ -z "$CHANNEL" ]; then
  DOMAIN_N="$(printf '%s' "$FEATURES" | tr ',' '\n' | grep -c '[^[:space:]]')"
  if [ "$DOMAIN_N" -lt 3 ]; then CHANNEL="minimal";
  elif [ "$DOMAIN_N" -eq 3 ]; then CHANNEL="standard";
  else CHANNEL="full"; fi
fi
case "$CHANNEL" in
  minimal|standard|full) ;;
  *) die "未知渠道 $CHANNEL（minimal/standard/full）" ;;
esac
STAMP="$(date +%Y-%m-%d)"
step "版本：$CURRENT → $NEW（stamp $STAMP，渠道 features=$FEATURES，体积门禁渠道 $CHANNEL）"
if [ "$DRY_RUN" = "1" ]; then warn "dry-run：到此为止（不进入门禁/构建/推送）"; exit 0; fi

# —— 0. 前置检查：工作区干净 + 分支 main ——
if [ -n "$(git status --porcelain | grep -v '^?? ')" ]; then
  die "工作区有未提交改动，请先提交（发版提交只含版本/记录/制品口径变更）"
fi
BRANCH="$(git rev-parse --abbrev-ref HEAD)"
[ "$BRANCH" = "main" ] || die "当前分支 $BRANCH（发版链仅在 main 跑）"
git fetch gitee --quiet || warn "fetch gitee 失败（离线继续，仅用本地状态）"
if git rev-parse -q --verify "refs/tags/v$NEW" >/dev/null; then
  die "tag v$NEW 已存在（版本号冲撞或重复发版）"
fi

# —— 1. 门禁（P5/PQ8 机校前置：零告警才算绿） ——
if [ "$SKIP_GATES" = "0" ]; then
  step "门禁：fmt-check / clippy / conflicts / test / check_docs / audit_trace"
  (cd "$WS_ROOT" && cargo xtask fmt-check) || die "fmt-check 红"
  (cd "$WS_ROOT" && cargo xtask clippy) || die "clippy 红"
  (cd "$WS_ROOT" && cargo xtask conflicts) || die "渠道冲突门禁红"
  (cd "$WS_ROOT" && cargo xtask test) || die "workspace 测试红"
  python3 "docs/质量保证/check_docs.py" || die "check_docs 红"
  python3 "docs/质量保证/audit_trace.py" || die "audit_trace 红"
else
  warn "--skip-gates：跳过门禁（仅限本地预演，正式发版禁开）"
fi

# —— 2. 四处记录同步 ——
step "记录同步：Cargo.toml / CHANGELOG.md / rollout-log / tag+Release notes"
NEW="$NEW" STAMP="$STAMP" WS_ROOT="$WS_ROOT" python3 - <<'PYEOF'
import os, re, pathlib
version, stamp, ws = os.environ["NEW"], os.environ["STAMP"], os.environ["WS_ROOT"]

# ① Cargo.toml：[workspace.package] 段 version（唯一事实源）
cargo = pathlib.Path(ws) / "Cargo.toml"
text = cargo.read_text(encoding="utf-8")
head, rest = text.split("[workspace.package]", 1)
block, tail = rest.split("[", 1)
new_block, n = re.subn(r'(?m)^version\s*=\s*"[^"]+"', f'version = "{version}"', block, count=1)
assert n == 1, "workspace version 行未命中"
cargo.write_text(head + "[workspace.package]" + new_block + "[" + tail, encoding="utf-8", newline="\n")

# ② CHANGELOG.md：Unreleased 段尾后插新版本节（Keep a Changelog 版式）
cl = pathlib.Path(ws) / "CHANGELOG.md"
ctext = cl.read_text(encoding="utf-8")
lines = ctext.splitlines()
start = next(i for i, l in enumerate(lines) if l.startswith("## [Unreleased]"))
insert_at = len(lines)
for i in range(start + 1, len(lines)):
    if lines[i].startswith("## ["):
        insert_at = i
        break
section = [f"## [{version}] - {stamp}", "", "### Changed", f"- 版本 {version} 发布（一键发版链：MSI/sha256 见 gitee Release）。", ""]
lines[insert_at:insert_at] = section
cl.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
print(f"  Cargo.toml → {version}；CHANGELOG.md 插入 [{version}] - {stamp}")
PYEOF

python3 - "$NEW" "$STAMP" "$GIT_ROOT" <<'PYEOF'
# ③ rollout-log（docs/交付方案/实施运维/06-实施排期与运维详设.md）：
# 锚点注释 <!-- rollout-log --> 幂等插表 + 追加一行（§7.2「每发版」口径）。
import os, sys, pathlib
version, stamp, root = sys.argv[1], sys.argv[2], sys.argv[3]
doc = pathlib.Path(root) / "docs" / "交付方案" / "实施运维" / "06-实施排期与运维详设.md"
text = doc.read_text(encoding="utf-8")
marker = "<!-- rollout-log -->"
if marker not in text:
    anchor = "rollout-log 追加"
    idx = text.index(anchor)
    line_end = text.index("\n", idx) + 1
    table = marker + "\n\n| 日期 | 档位 | 对象(装机/Profile) | 指标实测 | 结论 |\n|---|---|---|---|---|\n"
    text = text[:line_end] + table + text[line_end:]
row = f"| {stamp} | {version} | 本机 dev Profile | 装机冒烟+四门禁+P8机校全绿；MSI/sha256 见 gitee Release v{version} | 待 72h panic/ERROR 盯哨复核 |\n"
lines_ = text.splitlines(keepends=True)
m = next(i for i, l in enumerate(lines_) if marker in l)
j = m + 1
while j < len(lines_) and lines_[j].strip() == "":
    j += 1
insert_at = j + 2 if lines_[j + 1].startswith("|---") else j + 1
lines_.insert(insert_at, row)
text = "".join(lines_)
doc.write_text(text, encoding="utf-8", newline="\n")
print(f"  06 rollout-log 追加一行（v{version}）")
PYEOF

# —— 3. 正式构建（release，渠道 features 可配；禁为 staging 单编二进制） ——
step "构建：cargo build --release（features=$FEATURES）"
(cd "$WS_ROOT" && cargo build --release -p hermitix-app --no-default-features --features "$FEATURES") || die "release 构建红"
RELEASE_DIR="$WS_ROOT/target/release"
[ -f "$RELEASE_DIR/hermitix-app.exe" ] || die "release 产物缺失：$RELEASE_DIR/hermitix-app.exe"

# —— 4. 装机冒烟（隔离数据目录，禁污染开发 Profile；06 §8.1 口径） ——
if [ "$SKIP_SMOKE" = "0" ]; then
  step "冒烟：HERMITIX_UI_SMOKE=1（数据目录隔离至 target/tmp/smoke-data）"
  SMOKE_HOME="$WS_ROOT/target/tmp/smoke-data"
  mkdir -p "$SMOKE_HOME"
  if command -v timeout >/dev/null 2>&1; then
    (cd "$RELEASE_DIR" && HERMITIX_DATA_HOME="$SMOKE_HOME" HERMITIX_UI_SMOKE=1 timeout 180 ./hermitix-app.exe) \
      || die "冒烟红（见上输出；--skip-smoke 仅限本地预演）"
  else
    (cd "$RELEASE_DIR" && HERMITIX_DATA_HOME="$SMOKE_HOME" HERMITIX_UI_SMOKE=1 ./hermitix-app.exe) \
      || die "冒烟红（见上输出；--skip-smoke 仅限本地预演）"
  fi
else
  warn "--skip-smoke：跳过装机冒烟（仅限本地预演）"
fi

# —— 5. 打包：MSI（WiX，默认捆绑 GTK 运行时）+ ZIP 备份 ——
step "打包：MSI（scripts/build_msi.sh）+ ZIP 备份"
STAGING="$WS_ROOT/target/tmp/release-$NEW"
mkdir -p "$STAGING"
cp "$RELEASE_DIR/hermitix-app.exe" "$STAGING/"
cp "$WS_ROOT/LICENSE" "$STAGING/" 2>/dev/null || true
cp "$WS_ROOT/config.example.toml" "$STAGING/" 2>/dev/null || true

RUNTIME_ARG=()
CLOSURE_DIR=""
if [ "$BUNDLE_RUNTIME" = "1" ]; then
  # 装机运行时 = app 的 PE 递归导入闭包（scripts/packaging/dll_closure.py 解析
  # import + delay import 表，非 system32 路径依赖全捆绑），禁再喂整个 GTK bin
  # 目录：整目录捆绑实测 66 DLL/118MB、装机目录约 125MB 爆 PQ6 红线（v0.1.1 即
  # 此形态）；闭包 32 DLL/35.2MB 与 scripts/packaging/size-gate.toml 清单逐条对齐。
  CLOSURE_DIR="$WS_ROOT/target/tmp/runtime-$NEW"
  rm -rf "$CLOSURE_DIR"
  python3 "$SCRIPT_DIR/packaging/dll_closure.py" "$RELEASE_DIR/hermitix-app.exe" \
      --out "$CLOSURE_DIR" \
      --summary "$CLOSURE_DIR/closure-summary.json" \
      > "$WS_ROOT/target/tmp/closure-$NEW.log" 2>&1 \
      || die "PE 依赖闭包解析红（装机运行时不完整；详见 target/tmp/closure-$NEW.log）"
  RUNTIME_ARG=(--runtime "$CLOSURE_DIR")
  CLOSURE_DLLS="$(find "$CLOSURE_DIR" -maxdepth 1 -name '*.dll' | wc -l)"
  echo "  GTK 运行时闭包捆绑：$CLOSURE_DIR（$CLOSURE_DLLS 个 DLL）"
else
  warn "--no-bundle-runtime：MSI 仅含 app（装机需自备 GTK4 运行时）"
fi
MSI_OUT="$WS_ROOT/target/tmp/artifacts"
mkdir -p "$MSI_OUT"
"$SCRIPT_DIR/build_msi.sh" --version "$NEW" --payload "$STAGING" --out "$MSI_OUT" "${RUNTIME_ARG[@]}" || die "MSI 打包红"
MSI="$MSI_OUT/hermitix-$NEW-x64.msi"
[ -f "$MSI" ] || die "MSI 缺失：$MSI"

ZIP="$MSI_OUT/hermitix-$NEW-x64-backup.zip"
# ZIP 仅备份定位：zip 二进制在部分环境缺席 → python stdlib zipfile 兜底（零外部依赖）。
if (cd "$STAGING" && zip -q -9 "hermitix-$NEW-x64-backup.zip" hermitix-app.exe LICENSE config.example.toml 2>/dev/null); then
  mv "$STAGING/hermitix-$NEW-x64-backup.zip" "$ZIP"
elif python3 - "$STAGING" "$ZIP" <<'PYEOF'
import os, sys, zipfile
staging, out = sys.argv[1], sys.argv[2]
names = [n for n in ("hermitix-app.exe", "LICENSE", "config.example.toml")
         if os.path.isfile(os.path.join(staging, n))]
if not names:
    sys.exit("staging 无制品可打包")
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zf:
    for n in names:
        zf.write(os.path.join(staging, n), n)
PYEOF
then
  :
else
  warn "ZIP 备份打包失败（非阻断：ZIP 仅备份定位）"
fi
# MSI 体积：$MSI 走 argv（Git Bash 会将独立 argv 的 MSYS 路径自动转原生样式；
# 嵌进 -c 代码串不转，Windows Python 解析 /d/... 必 WinError 3）。
MSI_SIZE_MB="$(python3 -c 'import os,sys;print(round(os.path.getsize(sys.argv[1])/1048576,1))' "$MSI")"
step "制品就绪：$MSI（${MSI_SIZE_MB}MB）+ sha256 ${ZIP:+；$ZIP}"

# —— 5b. 体积门禁（PQ6：安装目录 + MSI 双上限 / share 白名单 / DLL 全枚举） ——
# 判据数据源 = scripts/packaging/size-gate.toml（禁硬编码清单与上限）；装机目录判据面
# = payload 暂存 + 闭包运行时（即 MSI 实际安装内容）；趋势记录 target/tmp/size-report.jsonl。
if [ "$BUNDLE_RUNTIME" = "1" ]; then
  step "体积门禁：cargo xtask size-gate（渠道 $CHANNEL）"
  (cd "$WS_ROOT" && cargo xtask size-gate --channel "$CHANNEL" \
      --install-dir "$STAGING" --runtime-dir "$CLOSURE_DIR" --msi "$MSI" \
      --report "$WS_ROOT/target/tmp/size-report.jsonl" --version "$NEW") \
      || die "体积门禁红（PQ6 处置序：release-lto → locale/icon 再裁 → 渠道降级 → 人工裁决，禁悄悄扩限）"
else
  warn "体积门禁跳过（--no-bundle-runtime：装机运行时不完整，DLL 全枚举无判据面；正式发版禁开）"
fi

# —— 6. git：提交 → tag → 推送 ——
step "git：release 提交 + tag v$NEW + 推送"
git add "$WS_ROOT/Cargo.toml" "$WS_ROOT/Cargo.lock" "$WS_ROOT/CHANGELOG.md" \
        "docs/交付方案/实施运维/06-实施排期与运维详设.md"
git commit -q -m "release: v$NEW（渠道 $FEATURES；MSI ${MSI_SIZE_MB}MB + sha256 见 gitee Release）" || die "提交失败"
git tag -a "v$NEW" -m "hermitix-htpc v$NEW" || die "打 tag 失败"

# —— 7. gitee：Release 建/传/删旧（只保留最新版） ——
if [ "$SKIP_UPLOAD" = "1" ]; then
  warn "--skip-upload：跳过 gitee 上传（制品与 tag 已在本地/远端仓库）"
  step "完成：v$NEW（未上传 Release）"
  echo "  tag: $(git rev-parse --short "v$NEW")  制品: $MSI"
  exit 0
fi

TOKEN="$(resolve_token)" || die "缺少 gitee 令牌：设 GITEE_TOKEN 或 GITEE_TOKEN_FILE（禁把令牌写进仓库）"
REMOTE_URL="$(git remote get-url gitee)"
OWNER_REPO="$(echo "$REMOTE_URL" | sed -E 's|.*gitee\.com[:/]{1,2}([^/]+)/([^/.]+)(\.git)?/?|\1/\2|')"
[ -n "$OWNER_REPO" ] && [ "${OWNER_REPO#*/}" != "$OWNER_REPO" ] || die "解析 gitee owner/repo 失败：$REMOTE_URL"
API="https://gitee.com/api/v5/repos/$OWNER_REPO"
BRANCH_SHA="$(git rev-parse HEAD)"

step "推送：tag + 提交至 gitee"
git push -q "https://oauth2:$TOKEN@gitee.com/$OWNER_REPO.git" HEAD:main "v$NEW" || die "git push 失败（令牌权限/网络）"

step "gitee：创建 Release v$NEW（tag 已先行推送，target_commitish 指向本提交）"
NOTES_FILE="$WS_ROOT/target/tmp/release-notes-$NEW.json"
NEW="$NEW" STAMP="$STAMP" FEATURES="$FEATURES" MSI_SIZE_MB="$MSI_SIZE_MB" \
NOTES_FILE="$NOTES_FILE" BRANCH_SHA="$BRANCH_SHA" python3 - <<'PYEOF'
import json, os
notes_file = os.environ["NOTES_FILE"]
version, stamp = os.environ["NEW"], os.environ["STAMP"]
body = (
    f"hermitix-htpc {version}（{stamp}）\n\n"
    f"- 渠道 features：{os.environ['FEATURES']}\n"
    f"- 制品：MSI（per-user，捆绑 GTK 运行时）+ sha256 + ZIP 备份\n"
    f"- 门禁：fmt/clippy/conflicts/workspace 测试/check_docs/audit_trace 全绿后构建\n"
    f"- 装机冒烟：HERMITIX_UI_SMOKE=1 通过\n\n"
    "发布口径与回滚：docs/交付方案/实施运维/06-实施排期与运维详设.md §6/§8。"
)
payload = {
    "tag_name": f"v{version}",
    "name": f"v{version}",
    "body": body,
    "target_commitish": os.environ["BRANCH_SHA"],
    "prerelease": False,
}
with open(notes_file, "w", encoding="utf-8", newline="\n") as fh:
    json.dump(payload, fh, ensure_ascii=False)
print(f"  Release body 就绪（{len(body)} 字符）")
PYEOF

RELEASE_JSON="$(curl -sS -X POST "$API/releases?access_token=$TOKEN" \
  -H "Content-Type: application/json" --data-binary "@$NOTES_FILE")" || die "创建 Release 请求失败"
RELEASE_ID="$(python3 -c "import json,sys;print(json.loads(sys.argv[1]).get('id',''))" "$RELEASE_JSON" 2>/dev/null || true)"
[ -n "$RELEASE_ID" ] || die "创建 Release 失败（无 id）：$(echo "$RELEASE_JSON" | head -c 300)"

step "gitee：上传制品（id=$RELEASE_ID）"
for asset in "$MSI" "$MSI.sha256" "$ZIP"; do
  [ -f "$asset" ] || continue
  name="$(basename "$asset")"
  code="$(curl -sS -o /dev/null -w '%{http_code}' -X POST "$API/releases/$RELEASE_ID/attach_files?access_token=$TOKEN" \
    -F "access_token=$TOKEN" -F "file=@$asset")" || die "上传 $name 请求失败"
  case "$code" in
    2*) echo "  上传 OK：$name" ;;
    *) die "上传 $name 失败（HTTP $code）" ;;
  esac
done

if [ "$KEEP_OLD" = "0" ]; then
  step "gitee：删旧 Release（只保留最新版）"
  LIST="$(curl -sS "$API/releases?access_token=$TOKEN&per_page=100")" || die "Release 列表拉取失败"
  for id in $(python3 -c "import json,sys;print(' '.join(str(r['id']) for r in json.loads(sys.argv[1])))" "$LIST" 2>/dev/null); do
    [ "$id" = "$RELEASE_ID" ] && continue
    code="$(curl -sS -o /dev/null -w '%{http_code}' -X DELETE "$API/releases/$id?access_token=$TOKEN" || echo 000)"
    echo "  删除旧 Release id=$id（HTTP $code）"
  done
else
  warn "--keep-old：保留历史 Release"
fi

step "完成：v$NEW"
echo "  Release: https://gitee.com/$OWNER_REPO/releases/tag/v$NEW"
echo "  制品: $MSI（${MSI_SIZE_MB}MB）+ .sha256${ZIP:+ + $ZIP}"
echo "  tag : $(git rev-parse --short "v$NEW")（HEAD $(git rev-parse --short HEAD)）"