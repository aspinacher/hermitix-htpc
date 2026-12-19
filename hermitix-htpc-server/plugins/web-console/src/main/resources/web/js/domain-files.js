/* ===== js/domain-files.js — 文件管理域（A 版：浏览+下载）数据与接线（HX.files）。
 * 端点契约（storage-plugin FsEndpoints 实读）：GET /api/fs/list?path= → data.{path,root,rootMissing,truncated,entries[{name,type,size,mtime}]}；
 * GET /api/fs/download?path= → 文件流（Content-Disposition attachment）。admin-only（403/401 由 api() 透传→可见错误）。
 * A 版只读：无上传/删/改/移（完整版后续批）。渲染层=HX.filesTiles（js/files-tiles.js）。
 * IIFE + window.HX 命名空间；loadFiles 经 app.js 别名表暴露全局（shell.js DOMAINS load 引用）。===== */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* 视图状态：当前相对路径（空=根）、条目、根信息、排序、选中。 */
  const FILES = {
    path: "", entries: [], root: "", rootMissing: false, truncated: false,
    sortKey: "name", sortDir: "asc", selectedName: null
  };

  /** 排序比较：目录恒优先（File Station/资源管理器「文件夹置顶」心智），再按 sortKey。 */
  function filesCompare(a, b) {
    const aDir = a && a.type === "dir", bDir = b && b.type === "dir";
    if (aDir !== bDir) return aDir ? -1 : 1;
    const dir = FILES.sortDir === "desc" ? -1 : 1;
    const key = FILES.sortKey;
    if (key === "size") {
      const av = a && a.size != null ? Number(a.size) : -1;
      const bv = b && b.size != null ? Number(b.size) : -1;
      return (av - bv) * dir;
    }
    if (key === "mtime") {
      const av = String((a && a.mtime) || ""), bv = String((b && b.mtime) || "");
      return (av < bv ? -1 : av > bv ? 1 : 0) * dir;
    }
    const av = String((a && a.name) || "").toLowerCase(), bv = String((b && b.name) || "").toLowerCase();
    return (av < bv ? -1 : av > bv ? 1 : 0) * dir;
  }

  function filesSorted() {
    return FILES.entries.slice().sort(filesCompare);
  }

  /** 计数行：共 N 项（M 目录）；截断标记可见（R2）。 */
  function filesRenderCount() {
    const el = $("filesCount");
    if (!el) return;
    if (FILES.rootMissing) { el.textContent = ""; return; }
    const dirs = FILES.entries.filter(x => x && x.type === "dir").length;
    // 整句键+占位替换（en 语序不同，逐词 T() 拼接不可译——申报）
    let text = T("共 {n} 项（{d} 个目录）").replace("{n}", String(FILES.entries.length)).replace("{d}", String(dirs));
    if (FILES.truncated) text += " · " + T("目录条目超过上限，仅显示前 1000 项");
    el.textContent = text;
  }

  /** 空态/错误态容器切换：表格隐藏 + filesEmpty 显示（EmptyState 在 <table> 内是非法嵌套——申报）。 */
  function filesShowEmpty(spec) {
    const wrap = $("filesTableWrap");
    const emptyBox = $("filesEmpty");
    const table = $("filesTable");
    if (wrap) wrap.classList.add("hide");
    if (table) table.innerHTML = "";
    if (emptyBox) {
      emptyBox.classList.remove("hide");
      EmptyState.show(emptyBox, spec);
    }
  }

  /** 列表区三态：根缺失引导 / 空目录 / 正常渲染（选中态+排序态+接线）。 */
  function filesRenderView() {
    const upBtn = $("filesUpBtn");
    if (upBtn) {
      upBtn.disabled = FILES.path === "";
      // 第316轮验收修正：上级按钮此前仅有 disabled 状态管理、无点击监听（E2E 实测点击无响应）；dataset 守卫保证只接线一次，renderView 重复调用幂等。
      if (!upBtn.dataset.upWired) { upBtn.addEventListener("click", filesUp); upBtn.dataset.upWired = "1"; }
    }
    if (HX.filesTiles) HX.filesTiles.renderFilesCrumbs($("filesCrumbs"), FILES.path, p => loadFiles(p));
    if (FILES.rootMissing) {
      // 空态引导（不报错）：根缺失=服务器侧 fs.root 目录未创建——给出根路径供管理员定位（admin-only 视图）
      filesShowEmpty({ text: T("浏览根目录不存在，请在服务器端创建该目录后刷新：") + FILES.root });
      filesRenderCount();
      return;
    }
    if (!FILES.entries.length) {
      filesShowEmpty({ text: T("该目录为空") });
      filesRenderCount();
      return;
    }
    const wrap = $("filesTableWrap");
    const emptyBox = $("filesEmpty");
    if (wrap) wrap.classList.remove("hide");
    if (emptyBox) emptyBox.classList.add("hide");
    if (HX.filesTiles) {
      HX.filesTiles.renderFilesList($("filesTable"), filesSorted(), {
        sortKey: FILES.sortKey, sortDir: FILES.sortDir, selectedName: FILES.selectedName,
        onSort: key => filesSortBy(key),
        onSelect: en => filesSelect(en),
        onOpen: en => filesEnter(en),
        onDownload: en => filesDownload(en)
      });
    }
    filesRenderCount();
  }

  /** 列头排序：同列点按翻转方向，异列重置 asc（资源管理器列头范式）。 */
  function filesSortBy(key) {
    if (!key) return;
    if (FILES.sortKey === key) FILES.sortDir = FILES.sortDir === "asc" ? "desc" : "asc";
    else { FILES.sortKey = key; FILES.sortDir = "asc"; }
    filesRenderView();
  }

  /** 选中（单击行）：高亮重渲；下载钮点击前同步选中态。 */
  function filesSelect(en) {
    FILES.selectedName = en && en.name != null ? String(en.name) : null;
    filesRenderView();
  }

  /** 双击目录=进入；拼接相对路径（根内分隔符统一 /，后端 normalize 容错）。 */
  function filesEnter(en) {
    if (!en || en.type !== "dir") return;
    const name = en.name != null ? String(en.name) : "";
    if (!name) return;
    loadFiles(FILES.path === "" ? name : FILES.path + "/" + name);
  }

  /** 上级按钮：去掉末段。 */
  function filesUp() {
    if (FILES.path === "") return;
    const segs = FILES.path.split("/").filter(s => s.length > 0);
    segs.pop();
    loadFiles(segs.join("/"));
  }

  /** 面包屑跳转（renderFilesCrumbs onPick）。 */
  function filesCrumbPick(path) {
    loadFiles(path || "");
  }

  /**
   * 下载（A 版唯一出口）：带会话 token fetch → blob → a.download（先例=photoDownloadOriginal）。
   * 失败可见（toast，R2）；成功给轻量 toast 反馈。
   */
  async function filesDownload(en) {
    const name = en && en.name != null ? String(en.name) : "";
    if (!name) return;
    const rel = FILES.path === "" ? name : FILES.path + "/" + name;
    try {
      const tk = (globalThis.HX && HX.core && HX.core.__live) ? HX.core.__live.token.get() : "";
      const resp = await fetch("/api/fs/download?path=" + encodeURIComponent(rel), { headers: { "Authorization": "Bearer " + tk } });
      if (!resp.ok) throw new Error("HTTP " + resp.status);
      const blob = await resp.blob();
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = name;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(a.href), 4000);
      toast(T("开始下载：") + name, true);
    } catch (e) {
      toast(T("下载失败：") + (e.message || e), false);
    }
  }

  /** 刷新按钮：重拉当前目录。 */
  function filesReload() {
    loadFiles(FILES.path);
  }

  /**
   * 域加载入口（shell.js DOMAINS load / harness fns / run.js E2E 同源）：拉当前路径列表并渲染。
   * 失败可见（R2）：视图内 failMsg+重试钮 + toast；网络异常不静默。
   */
  async function loadFiles(pathOverride) {
    const path = pathOverride != null ? pathOverride : FILES.path;
    const msg = $("filesMsg");
    if (msg) msg.textContent = "";
    try {
      const { resp, body } = await api("/api/fs/list?path=" + encodeURIComponent(path || ""));
      if (!resp.ok) {
        const detail = (body && body.message) ? String(body.message) : "HTTP " + resp.status;
        throw new Error(detail);
      }
      const d = (body && body.data) || {};
      FILES.path = d.path != null ? String(d.path) : "";
      FILES.entries = Array.isArray(d.entries) ? d.entries : [];
      FILES.root = d.root != null ? String(d.root) : "";
      FILES.rootMissing = !!d.rootMissing;
      FILES.truncated = !!d.truncated;
      FILES.selectedName = null;
      filesRenderView();
    } catch (e) {
      FILES.entries = [];
      FILES.rootMissing = false;
      if (msg) failMsg(msg, T("文件加载失败：") + (e.message || e), () => loadFiles(path));
      if (typeof EmptyState !== "undefined") {
        filesShowEmpty({ kind: "error", text: T("文件加载失败：") + (e.message || e) });
      }
      filesRenderCount();
      toast(T("文件加载失败：") + (e.message || e), false);
    }
  }

  HX.files = {
    loadFiles, filesEnter, filesUp, filesCrumbPick, filesDownload, filesReload, filesSortBy, filesSelect,
    filesCompare, filesSorted,
    __live: { state: FILES }
  };
})();
