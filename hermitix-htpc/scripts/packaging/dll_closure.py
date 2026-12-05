#!/usr/bin/env python3
"""装机运行时 DLL 闭包解析与装配（PKG-01 / 06 §PQ6 配套）。

背景：scripts/build_msi.sh 的 --runtime 语义 = 「把该目录顶层 *.dll 全部捆进
MSI」。历史上 release.sh 直接把整个 GTK gvsbuild bin 目录喂进去——实测 66 个
DLL / 118MB，装机目录约 125MB，爆 PQ6 红线（v0.1.1 即此形态）。本脚本把
「运行时目录」收紧为 app 的真实依赖闭包：从 exe 出发递归解析 PE import 表
（含 delay import），只捆绑非 system32 路径依赖。

判据口径：
- 唯一事实源 = exe 的 PE 递归导入闭包（import + delay import 全表递归，
  非 ldd 单层——ldd 曾漏掉解析自 /mingw64/bin 的 zlib1.dll）；
- 解析序复刻 Windows 加载器（SafeDllSearchMode）：exe 目录 → System32 →
  SysWOW64 → PATH 序，同名取首个在场实体；
- system32/SysWOW64 路径依赖 = 装机自带，不捆不递归；
- api-ms-win-*/ext-ms-win-* API 集 = 操作系统常驻（Win10+），不捆不算未解析；
- 未解析的非 API 集 DLL = 闭包不完整（装机会缺件），exit 1 显式失败。

用法：
  python3 dll_closure.py <exe> [src-dirs...] [--out <dir>] [--summary <json>]
  --out     把闭包 DLL 扁平拷进该目录（装机目录布局）
  --summary 另写一份 JSON 汇总（默认与 --out 同名目录 closure-summary.json）
JSON 汇总写 stdout（UTF-8）。
"""
import json
import os
import shutil
import struct
import sys

SYSTEM_ROOT_ENV = "SystemRoot"


def u16(b, o):
    return struct.unpack_from("<H", b, o)[0]


def u32(b, o):
    return struct.unpack_from("<I", b, o)[0]


def u64(b, o):
    return struct.unpack_from("<Q", b, o)[0]


ORD64 = 0x8000000000000000
ORD32 = 0x80000000


def parse_imports(path):
    """解析一个 PE 的 import + delay import 表，返回 DLL 名集合。"""
    names = set()
    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError:
        return names
    if data[:2] != b"MZ":
        return names
    e_lfanew = u32(data, 0x3C)
    if e_lfanew + 4 > len(data) or data[e_lfanew : e_lfanew + 4] != b"PE\0\0":
        return names
    coff = e_lfanew + 4
    n_sections = u16(data, coff + 2)
    opt_size = u16(data, coff + 16)
    opt = coff + 20
    magic = u16(data, opt)
    pe32plus = magic == 0x20B
    ddir_off = opt + (112 if pe32plus else 96)
    sec = opt + opt_size

    def rva2off(rva):
        for i in range(n_sections):
            s = sec + i * 40
            vsize, vaddr, rsize, raddr = (
                u32(data, s + 8),
                u32(data, s + 12),
                u32(data, s + 16),
                u32(data, s + 20),
            )
            if vaddr <= rva < vaddr + max(vsize, rsize):
                return raddr + (rva - vaddr)
        return None

    tsize = 8 if pe32plus else 4

    def thunk(v):
        return u64(data, v) if pe32plus else u32(data, v)

    ord_flag = ORD64 if pe32plus else ORD32
    name_mask = (~ord_flag) & 0xFFFFFFFFFFFFFFFF

    def dll_name(rva):
        off = rva2off(rva & 0xFFFFFFFF)
        if off is None:
            return None
        end = data.find(b"\0", off)
        if end < 0:
            return None
        return data[off:end].decode("ascii", "replace")

    # ① 标准 import 表（data directory slot 1）
    rva, size = u32(data, ddir_off + 8), u32(data, ddir_off + 12)
    if rva and size:
        off = rva2off(rva)
        if off is not None:
            i = 0
            while True:
                desc = off + i * 20
                if desc + 20 > len(data):
                    break
                ilt, _ts, _fwd, dll_rva, ft = (
                    u32(data, desc),
                    u32(data, desc + 4),
                    u32(data, desc + 8),
                    u32(data, desc + 12),
                    u32(data, desc + 16),
                )
                if dll_rva == 0 and ilt == 0:
                    break
                name = dll_name(dll_rva)
                if name:
                    names.add(name)
                i += 1
    # ② delay import 表（slot 14）：运行期 LoadLibrary，装机同样需要
    rva, size = u32(data, ddir_off + 14 * 8), u32(data, ddir_off + 14 * 8 + 4)
    if rva and size:
        off = rva2off(rva)
        if off is not None:
            i = 0
            while True:
                desc = off + i * 32
                if desc + 32 > len(data):
                    break
                dll_rva = u32(data, desc + 4)
                if dll_rva == 0:
                    break
                name = dll_name(dll_rva)
                if name:
                    names.add(name)
                i += 1
    return names


def is_api_set(name):
    """Windows API 集（操作系统常驻，不捆不算未解析）。"""
    low = name.lower()
    return low.startswith("api-ms-win-") or low.startswith("ext-ms-win-")


def norm_dir(path):
    """归一化目录判据（normcase+abspath）：与 found 路径的比较必须同侧同形——
    原始 os.path.join 产物可能是混合分隔符（SystemRoot 形变时得混合路径），
    而 abspath(found) 恒归一为反斜杠；两侧不同形即把
    系统 DLL 误判为非系统 → System32 全家捆进装机目录（D-PKG-01 实证：嵌套
    bash 调用下 SystemRoot 形变，105 个 DLL/91.7MB 过捆）。"""
    return os.path.normcase(os.path.abspath(path))


def system_dirs():
    sysroot = os.environ.get(SYSTEM_ROOT_ENV, r"C:\Windows")
    dirs = [os.path.join(sysroot, "System32")]
    wow = os.path.join(sysroot, "SysWOW64")
    if os.path.isdir(wow):
        dirs.append(wow)
    return [norm_dir(d) for d in dirs]


def search_dirs(exe_dir):
    """Windows 加载器搜索序：exe 目录 → System32 → SysWOW64 → PATH 序。"""
    dirs = [exe_dir]
    sysroot = os.environ.get(SYSTEM_ROOT_ENV, r"C:\Windows")
    dirs.append(os.path.join(sysroot, "System32"))
    wow = os.path.join(sysroot, "SysWOW64")
    if os.path.isdir(wow):
        dirs.append(wow)
    for p in os.environ.get("PATH", "").split(os.pathsep):
        p = p.strip().strip('"')
        if p and os.path.isdir(p):
            dirs.append(p)
    return dirs


def main(argv):
    exe = None
    out = None
    summary_path = None
    src_dirs = []
    i = 1
    while i < len(argv):
        a = argv[i]
        if a == "--out":
            i += 1
            if i >= len(argv):
                print("dll_closure: --out 缺少目录参数", file=sys.stderr)
                return 2
            out = argv[i]
        elif a == "--summary":
            i += 1
            if i >= len(argv):
                print("dll_closure: --summary 缺少文件参数", file=sys.stderr)
                return 2
            summary_path = argv[i]
        elif a.startswith("-"):
            print("dll_closure: 未知参数：%s" % a, file=sys.stderr)
            return 2
        elif exe is None:
            exe = a
        else:
            src_dirs.append(a)
        i += 1
    if exe is None or not os.path.isfile(exe):
        print("dll_closure: 需要已存在的 exe 路径（首个位置参数）", file=sys.stderr)
        return 2

    exe = os.path.abspath(exe)
    exe_dir = os.path.dirname(exe)
    sysdirs = system_dirs()
    search = search_dirs(exe_dir) + [os.path.abspath(d) for d in src_dirs]

    # BFS 闭包：从 exe 自身出发（exe 的导入 = 第一层）。
    resolved = {}  # lower-name -> path（None = 未解析）
    queue = [os.path.basename(exe)]
    while queue:
        name = queue.pop(0)
        key = name.lower()
        if key in resolved:
            continue
        found = None
        for d in search:
            cand = os.path.join(d, name)
            if os.path.isfile(cand):
                found = cand
                break
        resolved[key] = found
        if found is None:
            if not is_api_set(name):
                print("UNRESOLVED: %s" % name, file=sys.stderr)
            continue
        if is_api_set(key):
            continue  # API 集：OS 常驻，不捆不递归（禁捆桩 DLL 遮蔽系统 API 集）
        if norm_dir(os.path.dirname(found)) in sysdirs:
            continue  # 系统 DLL：不捆、不递归
        try:
            names = parse_imports(found)
        except Exception as exc:  # 解析失败显式暴露，禁静默跳过
            print("PARSE-FAIL %s: %s" % (found, exc), file=sys.stderr)
            names = set()
        for n in names:
            if n.lower() not in resolved:
                queue.append(n)

    bundled = {}
    for k, v in resolved.items():
        if v is None:
            continue
        if norm_dir(os.path.dirname(v)) in sysdirs:
            continue
        if not k.endswith(".dll"):  # exe 自身不入捆绑集
            continue
        if is_api_set(k):  # API 集禁捆（见 BFS 同名分支）
            continue
        bundled[k] = v

    files = []
    if out:
        os.makedirs(out, exist_ok=True)
        # 清存量 .dll：闭包目录是脚本专属输出，残留 DLL = 打包进不该捆的文件
        # （gate 的「白名额外 = 0」会兜底抓到，这里从源头杜绝）。
        for stale in os.listdir(out):
            if stale.lower().endswith(".dll"):
                os.remove(os.path.join(out, stale))
        for k in sorted(bundled):
            dst = os.path.join(out, k)
            shutil.copy2(bundled[k], dst)
            files.append({"name": k, "src": bundled[k], "bytes": os.path.getsize(dst)})
    else:
        for k in sorted(bundled):
            files.append(
                {"name": k, "src": bundled[k], "bytes": os.path.getsize(bundled[k])}
            )

    unresolved = sorted(
        k for k, v in resolved.items() if v is None and not is_api_set(k)
    )
    total = sum(f["bytes"] for f in files)
    summary = {
        "exe": exe,
        "resolved": len(resolved),
        "bundled": len(bundled),
        "bundled_bytes": total,
        "bundled_mb": round(total / 1048576, 1),
        "unresolved": unresolved,
        "files": files,
    }
    text = json.dumps(summary, ensure_ascii=True, indent=2)
    if out:
        target = summary_path or os.path.join(out, "closure-summary.json")
        with open(target, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)
    print(text)
    if unresolved:
        print(
            "dll_closure: %d 个非 API 集 DLL 未解析（闭包不完整，装机会缺件）：%s"
            % (len(unresolved), ", ".join(unresolved)),
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
