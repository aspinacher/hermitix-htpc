#!/usr/bin/env bash
# hermitix-htpc MSI 打包（per-user，WiX 4/7；被 scripts/release.sh 调用，亦可独立手工跑）。
#
# 用法：
#   scripts/build_msi.sh --version X.Y.Z --payload <dir> --out <dir> [--runtime <gtk-bin-dir>] [--arch x64]
#
# 输入：
#   --payload  制品暂存目录（至少含 hermitix-app.exe）
#   --runtime  可选 GTK 运行时 bin 目录（*.dll 全部捆绑安装；装机无 GTK 时可运行）
# 输出：
#   --out/hermitix-<version>-<arch>.msi（+ 同名 .sha256）
#
# 纪律：模板在 scripts/packaging/hermitix.wxs.in（占位符渲染后落 target/msi/，
# 禁提交生成物）；UpgradeCode 为跨版本固定基础设施常量（换码=全新产品线）。
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WS_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
TEMPLATE="$WS_ROOT/scripts/packaging/hermitix.wxs.in"
# 跨版本固定升级码（基础设施常量：与版本无关，一经启用禁止更换）。
UPGRADE_CODE="6F3B1E7A-2C4D-4E5F-9A8B-1D2C3E4F5A6B"
ARCH="x64"
VERSION=""
PAYLOAD=""
OUT=""
RUNTIME=""

usage() {
  cat <<'EOF'
用法: scripts/build_msi.sh --version X.Y.Z --payload <dir> --out <dir> [--runtime <gtk-bin-dir>] [--arch x64]
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --payload) PAYLOAD="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    --runtime) RUNTIME="$2"; shift 2 ;;
    --arch) ARCH="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "未知参数：$1" >&2; usage >&2; exit 2 ;;
  esac
done

[ -n "$VERSION" ] || { echo "缺少 --version" >&2; exit 2; }
[ -n "$PAYLOAD" ] || { echo "缺少 --payload" >&2; exit 2; }
[ -n "$OUT" ] || { echo "缺少 --out" >&2; exit 2; }
[ -f "$PAYLOAD/hermitix-app.exe" ] || { echo "制品缺失：$PAYLOAD/hermitix-app.exe" >&2; exit 2; }
command -v wix >/dev/null 2>&1 || { echo "未找到 wix CLI（WiX 4/7；dotnet tool install --global wix）" >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "未找到 python3（模板渲染依赖）" >&2; exit 2; }
command -v cygpath >/dev/null 2>&1 || { echo "未找到 cygpath（Windows git-bash 路径转换依赖）" >&2; exit 2; }

BUILD_DIR="$WS_ROOT/target/msi"
mkdir -p "$BUILD_DIR" "$OUT"
WXS="$BUILD_DIR/hermitix-$VERSION.wxs"

# 路径一律转 Windows 原生路径（禁把 MSYS 的 /c/... 直喂 WiX——实测被解析成
# \c\... 找不到文件）；预先转好，python 侧只做纯文本替换。
PAYLOAD="$(cd "$PAYLOAD" && pwd)"
OUT="$(cd "$OUT" && pwd)"
PAYLOAD_WIN="$(cygpath -w "$PAYLOAD")"

# 可选捆绑：GTK 运行时 dll（装机无 GTK 时可运行）——生成 <File> 行清单。
EXTRA_LINES=""
if [ -n "$RUNTIME" ]; then
  [ -d "$RUNTIME" ] || { echo "--runtime 目录不存在：$RUNTIME" >&2; exit 2; }
  RUNTIME="$(cd "$RUNTIME" && pwd)"
  while IFS= read -r dll; do
    EXTRA_LINES="${EXTRA_LINES}$(cygpath -w "$dll")"$'\n'
  done < <(find "$RUNTIME" -maxdepth 1 -type f -name '*.dll' | sort)
fi

# 渲染模板（多行 EXTRA_FILES 与反斜杠路径禁走 sed——多行+逃义不可兼得；
# python3 侧只做纯文本替换，路径已在 bash 侧转好）。
EXTRA_LINES="$EXTRA_LINES" TEMPLATE="$TEMPLATE" WXS="$WXS" \
VERSION="$VERSION" UPGRADE_CODE="$UPGRADE_CODE" PAYLOAD_WIN="$PAYLOAD_WIN" \
python3 - <<'PYEOF'
import os
template = open(os.environ["TEMPLATE"], encoding="utf-8").read()
extra = "".join(
    '          <File Source="%s" />\n' % line.strip()
    for line in os.environ["EXTRA_LINES"].splitlines()
    if line.strip()
)
rendered = (
    template.replace("{{VERSION}}", os.environ["VERSION"])
    .replace("{{UPGRADE_CODE}}", os.environ["UPGRADE_CODE"])
    .replace("{{PAYLOAD_DIR}}", os.environ["PAYLOAD_WIN"])
    .replace("{{EXTRA_FILES}}", extra.rstrip("\n"))
)
assert "{{" not in rendered, "模板占位符未替换干净"
open(os.environ["WXS"], "w", encoding="utf-8", newline="\n").write(rendered)
print("==> 模板渲染 → %s（捆绑文件 %d 行）" % (os.environ["WXS"], len(extra.splitlines())))
PYEOF

MSI="$OUT/hermitix-$VERSION-$ARCH.msi"
echo "==> wix build（$ARCH）→ $MSI"
wix build -arch "$ARCH" -out "$MSI" "$WXS"

# 制品校验：sha256 随发布上传（06 §6.2：Release 带 MSI/sha256）。
SHA="$MSI.sha256"
sha256sum "$MSI" > "$SHA"
echo "==> 完成：$MSI"
echo "    $SHA"