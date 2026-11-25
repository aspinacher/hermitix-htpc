# -*- coding: utf-8 -*-
"""docs_probe.py — docs 门禁实跑探针（CWD 无关，零第三方依赖、零网络）。

背景（事故教训）：docs-gate 原 workflow 假设 CWD = 仓库根且 docs/ 就在仓库根下；实际仓库根下是客户端 workspace 的嵌套目录，cargo 步骤纷纷
加 working-directory 之后，docs 脚本一旦用相对路径调用就会指向错位目录。
本探针从自身路径上溯定位真正的仓库根，再用绝对路径 + cwd=ROOT 实跑门禁，
调用方（CI 或本地任意目录）无需关心自己站在哪。

做什么：
  1. 定位仓库根：从本文件所在目录逐级上溯，找第一个含 docs/质量保证/check_docs.py
     的目录；找不到即红（含行动提示）——防止在临时 clone / 副本里"自动放行"。
  2. 断言门禁依赖在位：check_docs.py、audit_trace.py、docs/.markdownlint.json；
     任一缺失即红并逐条给出行动提示（不静默绿、不静默跳）。
  3. 以仓库根为 CWD，用当前解释器依次实跑两个门禁脚本，打印各自退出码与 PASS/FAIL。
  4. 全部通过 exit 0；任一失败/缺失 exit 1。

用法：
    python scripts/ci/docs_probe.py          # 任意 CWD 均可
    python docs_probe.py --print-root        # 只打印探测到的仓库根（排障用）
"""

import subprocess
import sys
from pathlib import Path

GATE_SCRIPTS = [
    Path("docs") / "质量保证" / "check_docs.py",
    Path("docs") / "质量保证" / "audit_trace.py",
]
MARKDOWNLINT_CONFIG = Path("docs") / ".markdownlint.json"
# 定位仓库根用的锚点文件（与 GATE_SCRIPTS[0] 一致，单独命名表意）
ROOT_ANCHOR = Path("docs") / "质量保证" / "check_docs.py"


def find_root():
    """从本文件路径上溯定位仓库根；找不到返回 None。"""
    here = Path(__file__).resolve()
    for cand in [here.parent] + list(here.parents):
        if (cand / ROOT_ANCHOR).is_file():
            return cand
    return None


def emit_error(msg):
    print("::error::" + msg)
    print("[FAIL] " + msg)


def main(argv):
    if len(argv) == 2 and argv[1] == "--print-root":
        root = find_root()
        if root is None:
            emit_error("docs_probe: 未能定位仓库根（上溯全部父目录均无 %s）" % ROOT_ANCHOR.as_posix())
            return 1
        print(root)
        return 0

    if argv[1:]:
        print("用法：python docs_probe.py [--print-root]")
        return 2

    root = find_root()
    if root is None:
        emit_error(
            "docs_probe: 未能定位仓库根——从 %s 上溯所有父目录均不含 %s。"
            "若在临时 clone/副本里运行，本探针按红处理，不会自动放行。"
            % (Path(__file__).resolve().parent, ROOT_ANCHOR.as_posix())
        )
        return 1

    print("docs_probe: 仓库根 = %s" % root)

    # 1) 依赖在位断言（缺失即红、逐条行动提示）
    missing = [p.as_posix() for p in GATE_SCRIPTS + [MARKDOWNLINT_CONFIG] if not (root / p).is_file()]
    if missing:
        for m in missing:
            emit_error("docs_probe: 门禁依赖未入库或缺失：%s（请 git add 后重新推送；本门禁缺失即红，不放宽）" % m)
        return 1
    print("docs_probe: 门禁依赖在位（check_docs.py / audit_trace.py / .markdownlint.json）")

    # 2) 依次实跑（cwd=ROOT，绝对路径，解释器用 sys.executable 保证同版本）
    results = []
    for script in GATE_SCRIPTS:
        target = root / script
        print("docs_probe: 实跑 %s（cwd=%s）" % (script.as_posix(), root))
        proc = subprocess.run([sys.executable, str(target)], cwd=str(root))
        results.append((script.as_posix(), proc.returncode))
        print("docs_probe: %s 退出码 %d" % (script.as_posix(), proc.returncode))

    # 3) 汇总
    print("docs_probe: 汇总 %s" % "；".join("%s=%s" % (name, "PASS" if rc == 0 else "FAIL") for name, rc in results))
    if all(rc == 0 for _, rc in results):
        print("docs_probe: PASS")
        return 0
    emit_error("docs_probe: 文档一致性门禁未全过（见上方各脚本输出）")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))