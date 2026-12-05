#!/usr/bin/env bash
# size-gate 渠道体积实测彩排（REL-1 校准/重标工具；2026-12-05 入库）。
#
# 复刻 scripts/release.sh 的第 3~5b 段（构建之后）：装机冒烟 → PE 依赖闭包 →
# staging（exe+LICENSE+config.example.toml）→ WiX MSI（捆绑闭包）→ 体积门禁。
# 不跑门禁前置/版本同步/tag/上传——只产出「该渠道的实测体积」与门禁判定，
# 用于 size-gate.toml 上限校准与运行时迁移后的清单重录（D-PKG-02 先例）。
#
# 前置（本机实证）：bash（Git Bash）+ PATH 含 Rust/Git/MSYS2 ucrt64/Python、
# python3（可用 shim：exec /d/SoftWare/Python/python.exe）、wix（dotnet global
# tool，%USERPROFILE%\.dotnet\tools）、cygpath（Git Bash 自带）。
#
# 用法：scripts/packaging/rehearse-size-gate.sh <minimal|standard|full> <version>
# 输入：target/release/hermitix-app.exe 已按对应渠道特性构建。
# 输出：.tmp/ 下 rehearsal 产物（gitignore）+ 门禁判定 + 实测汇总。

#!/usr/bin/env bash
# size-gate 标准/完整渠道上限校准彩排（REL-1 剩项；PKG-01/PQ6）。
# 复刻 release.sh 3~5b 段（构建后）：装机冒烟 → 闭包 → staging → MSI → 体积门禁。
set -euo pipefail
WS='D:/WorkSpace/hermitix-htpc/hermitix-htpc'
TMP='D:/WorkSpace/hermitix-htpc/.tmp'
CHANNEL="${1:-standard}"
VERSION="${2:-0.1.2}"
case "$CHANNEL" in
  standard) FEATURES="media,vision,lobby" ;;
  full)     FEATURES="media,vision,music,book,lobby,office,learn" ;;
  minimal)  FEATURES="media" ;;
  *) echo "unknown channel $CHANNEL" >&2; exit 2 ;;
esac
REL="$WS/target/release"
[ -f "$REL/hermitix-app.exe" ] || { echo "release 产物缺失：$REL/hermitix-app.exe（先跑对应渠道构建）" >&2; exit 2; }

echo "==> [1/5] 装机冒烟（隔离数据目录）"
SMOKE_HOME="$TMP/smoke-$CHANNEL"
mkdir -p "$SMOKE_HOME"
(cd "$REL" && HERMITIX_DATA_HOME="$(cygpath -m "$SMOKE_HOME")" HERMITIX_UI_SMOKE=1 timeout 180 ./hermitix-app.exe) || { echo "冒烟红" >&2; exit 1; }

echo "==> [2/5] PE 闭包解析"
STAGING="$TMP/release-$CHANNEL"
CLOSURE="$TMP/runtime-$CHANNEL"
rm -rf "$STAGING" "$CLOSURE"; mkdir -p "$STAGING" "$CLOSURE"
cp "$REL/hermitix-app.exe" "$STAGING/"
cp "$WS/LICENSE" "$STAGING/" 2>/dev/null || true
cp "$WS/config.example.toml" "$STAGING/" 2>/dev/null || true
python3 "$WS/scripts/packaging/dll_closure.py" "$REL/hermitix-app.exe" --out "$CLOSURE" --summary "$CLOSURE/closure-summary.json" > "$TMP/closure-$CHANNEL.log" 2>&1 || { echo "闭包解析红（见 $TMP/closure-$CHANNEL.log）" >&2; exit 1; }
echo "  闭包 DLL：$(find "$CLOSURE" -maxdepth 1 -name '*.dll' | wc -l) 个"

echo "==> [3/5] MSI 构建（WiX，捆绑闭包）"
MSI_OUT="$TMP/artifacts-$CHANNEL"; mkdir -p "$MSI_OUT"
"$WS/scripts/build_msi.sh" --version "$VERSION" --payload "$STAGING" --out "$MSI_OUT" --runtime "$CLOSURE" || { echo "MSI 打包红" >&2; exit 1; }

echo "==> [4/5] 体积门禁（当前 $CHANNEL 行）"
(cd "$WS" && cargo xtask size-gate --channel "$CHANNEL" --install-dir "$STAGING" --runtime-dir "$CLOSURE" --msi "$MSI_OUT/hermitix-$VERSION-x64.msi" --report "$TMP/size-report.jsonl" --version "$VERSION") && GATE=0 || GATE=$?
echo "  GATE_EXIT=$GATE"

echo "==> [5/5] 实测汇总"
python3 - "$STAGING" "$CLOSURE" "$MSI_OUT/hermitix-$VERSION-x64.msi" "$GATE" <<'PYEOF'
import os, sys
staging, closure, msi, gate = sys.argv[1:5]
def dir_mb(d):
    total = 0
    for root, _, files in os.walk(d):
        for f in files:
            total += os.path.getsize(os.path.join(root, f))
    return round(total / 1048576, 1)
print(f"  install_dir(payload) = {dir_mb(staging)} MB")
print(f"  runtime(closure)     = {dir_mb(closure)} MB")
print(f"  install_dir(合计判据) = {round(dir_mb(staging) + dir_mb(closure), 1)} MB")
print(f"  msi                  = {round(os.path.getsize(msi) / 1048576, 1)} MB")
print(f"  gate_exit            = {gate}（0=PASS；1=FAIL=当前上限低于实测，需校准）")
PYEOF
