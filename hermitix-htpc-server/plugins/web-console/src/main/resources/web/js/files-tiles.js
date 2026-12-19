/* ===== js/files-tiles.js — 文件管理域渲染层（面包屑/列表/尺寸格式化；对标 Windows 资源管理器详细资料视图、
 * macOS Finder 列表视图、群晖 File Station 文件列表：面包屑+目录树、列=名称(图标)/大小/修改时间、选中态、行内下载钮）。
 * IIFE 暴露 HX.filesTiles；自包含（仅用 core.js 全局 $/T/esc/relTime 与 DOM 构造），无 app.js 别名需求
 * （先例=games-tiles.js 批）。数据与接线在 js/domain-files.js（HX.files）。===== */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /** 尺寸格式化（二进制单位，资源管理器口径 1024 进制；目录/缺失/非法 → 「—」）。 */
  function fmtFilesSize(size, type) {
    if (type === "dir" || size == null) return "—";
    const n = Number(size);
    if (!isFinite(n) || n < 0) return "—";
    if (n < 1024) return n + " B";
    const units = ["KB", "MB", "GB", "TB"];
    let v = n / 1024;
    let i = 0;
    while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
    return (v >= 100 ? String(Math.round(v)) : v.toFixed(1)) + " " + units[i];
  }

  /**
   * 面包屑：根段（文件夹图标）+ 逐段按钮（点击=导航）；末段 aria-current=page（当前位置，不可点）。
   * rootMissing → 单段根占位（引导文案在列表区，面包屑不报错）。path 空=根。
   */
  function renderFilesCrumbs(box, path, onPick) {
    if (!box) return;
    box.innerHTML = "";
    const segs = String(path || "").split("/").filter(s => s.length > 0);
    const mk = (label, target, isCurrent) => {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = label;
      if (isCurrent) {
        b.setAttribute("aria-current", "page");
        b.disabled = true;
      } else {
        b.onclick = () => { if (typeof onPick === "function") onPick(target); };
      }
      return b;
    };
    const sep = () => {
      const s = document.createElement("span");
      s.className = "crumb-sep";
      s.textContent = "/";
      s.setAttribute("aria-hidden", "true");
      return s;
    };
    box.appendChild(mk(T("根目录"), "", segs.length === 0));
    let acc = "";
    segs.forEach((seg, i) => {
      acc = acc === "" ? seg : acc + "/" + seg;
      box.appendChild(sep());
      box.appendChild(mk(seg, acc, i === segs.length - 1));
    });
  }

  /**
   * 列表渲染：表头（排序态 aria-sort）+ 行（图标/名称/大小/修改时间/操作）。
   * entries 元素契约 {name,type:dir|file,size,mtime}（/api/fs/list 实读）；null 字段全部安全降级。
   * opts: { sortKey, sortDir, selectedName, onOpen(entry), onDownload(entry), onSelect(entry) }。
   * 行单击=选中；目录双击=进入（onOpen）；文件行内下载钮=onDownload（A 版无打开/编辑，下载是唯一出口）。
   */
  function renderFilesList(tableEl, entries, opts) {
    if (!tableEl) return;
    opts = opts || {};
    tableEl.innerHTML = "";
    const rows = Array.isArray(entries) ? entries : [];

    // ---- 表头（列排序=资源管理器列头点击范式；aria-sort 标态）
    const thead = document.createElement("thead");
    const headRow = document.createElement("tr");
    const cols = [
      { key: "name", label: T("名称"), cls: "" },
      { key: "size", label: T("大小"), cls: "files-col-num" },
      { key: "mtime", label: T("修改时间"), cls: "files-col-num" },
      { key: "", label: T("操作"), cls: "files-ops" }
    ];
    cols.forEach(col => {
      const th = document.createElement("th");
      if (col.cls) th.className = col.cls;
      const span = document.createElement("span");
      span.textContent = col.label;
      th.appendChild(span);
      if (col.key) {
        th.setAttribute("data-files-sort", col.key);
        th.style.cursor = "pointer";
        th.setAttribute("role", "columnheader");
        const active = opts.sortKey === col.key;
        th.setAttribute("aria-sort", active ? (opts.sortDir === "desc" ? "descending" : "ascending") : "none");
        th.onclick = () => {
          if (typeof opts.onSort === "function") opts.onSort(col.key);
        };
      }
      headRow.appendChild(th);
    });
    thead.appendChild(headRow);
    tableEl.appendChild(thead);

    // ---- 表体
    const tbody = document.createElement("tbody");
    rows.forEach(en => {
      const name = en && en.name != null ? String(en.name) : "";
      const type = en && en.type === "dir" ? "dir" : "file";
      const tr = document.createElement("tr");
      tr.className = type === "dir" ? "files-dir" : "files-file";
      if (opts.selectedName != null && opts.selectedName === name) tr.className += " files-sel";
      tr.setAttribute("data-files-name", name);

      // 名称列：类型图标 + 名称（目录图标=folder 琥珀色，文件=蓝色，token 延续现有域视觉语言）
      const tdName = document.createElement("td");
      tdName.className = "files-col-name";
      // sprite 引用经 innerHTML 注入（CSP script-src self 合规，同 shell.js 域菜单 use href 先例）
      const icoSpan = document.createElement("span");
      icoSpan.className = "files-ico";
      icoSpan.innerHTML = '<svg class="hx-ico" width="16" height="16" aria-hidden="true"><use href="#hx-ic-' + (type === "dir" ? "folder" : "file") + '"/></svg>';
      tdName.appendChild(icoSpan);
      const nameSpan = document.createElement("span");
      nameSpan.textContent = name || "-";
      tdName.appendChild(nameSpan);

      // 大小列
      const tdSize = document.createElement("td");
      tdSize.className = "files-col-num";
      tdSize.textContent = fmtFilesSize(en ? en.size : null, type);

      // 修改时间列（相对时间，core.js relTime 同款口径）
      const tdTime = document.createElement("td");
      tdTime.className = "files-col-num";
      tdTime.textContent = relTime(en ? en.mtime : null);

      // 操作列：文件=行内下载钮（目录无下载）
      const tdOps = document.createElement("td");
      tdOps.className = "files-ops";
      if (type === "file") {
        const dl = document.createElement("button");
        dl.type = "button";
        dl.className = "btn ghost btn-sm";
        dl.textContent = T("下载");
        dl.onclick = (ev) => {
          if (ev && typeof ev.stopPropagation === "function") ev.stopPropagation();
          if (typeof opts.onSelect === "function") opts.onSelect(en);
          if (typeof opts.onDownload === "function") opts.onDownload(en);
        };
        tdOps.appendChild(dl);
      }

      tr.appendChild(tdName);
      tr.appendChild(tdSize);
      tr.appendChild(tdTime);
      tr.appendChild(tdOps);
      tr.onclick = () => { if (typeof opts.onSelect === "function") opts.onSelect(en); };
      tr.ondblclick = () => {
        if (type === "dir" && typeof opts.onOpen === "function") opts.onOpen(en);
      };
      tbody.appendChild(tr);
    });
    tableEl.appendChild(tbody);
  }

  HX.filesTiles = { fmtFilesSize, renderFilesCrumbs, renderFilesList };
})();
