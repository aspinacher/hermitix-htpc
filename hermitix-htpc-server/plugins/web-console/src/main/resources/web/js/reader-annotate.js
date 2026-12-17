/* ===== js/reader-annotate.js — 阅读器 EPUB 目录导航 + 选中高亮→笔记（2026-12-17 其他域 P0 批） =====
 * 新文件批（view-reader.js 654/800 行余量不足——KTV 批 music-ktv.js 同纪律）；ConsoleResources.ASSETS 白名单同步扩容（29→31 项）。
 * 阅读主链行为冻结（EPUB 加载/relocated 进度/字号/书签笔记抽屉均不动）——本文件只订阅 epub.js 事件与增建控件：
 *  - 目录：book.loaded.navigation（epub.js 0.2.x 形态；本构建 bundle 实读无 spine.getTOC，报告口径以 bundle 为准）→
 *    #epubCtl「目录」钮 + 左侧目录面板；点击=rendition.display(href)（Spine.get href 解析 bundle 实读；失败=可见 toast 不静默）。
 *  - 选中→高亮→笔记：rendition.on("selected")（Contents selectionchange 250ms 防抖→非折叠选区→CFI range 串，bundle 实读）→
 *    选区动作条（#epubArea 内浮动 chip）→笔记模态（选中文字只读预览+可选批注）→POST /api/books/{id}/notes
 *    （BookMarksEndpoints 已在役：position=CFI range 不透明串 ≤500、text ≤10240、201 回实体）→选中区即刻 <mark> 高亮；
 *    翻页 relocated 时 restoreReaderHighlights 以 rendition.getRange 恢复已存笔记（他章 CFI getRange 返回 undefined=跳过，翻到重试）。
 * 复用（勿重造）：笔记 CRUD=既有抽屉族端点；笔记列表刷新=HX.reader.loadReaderMarks；Modal/toast/EmptyState/mkGhostSm=shell/core 组件。
 * 触点：view-reader.js renderEpub 尾部一行钩子（HX.readerAnnotate.onEpubReady，读链零改动）；
 * 「目录」钮/chip/面板 DOM 本文件自建（直连 addEventListener，不加 data-act——shell.js 800 行触顶）。 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  let raRendition = null;   // 当前 rendition（onEpubReady 订阅；换书重建）
  let raBookId = "";        // 当前书 id（notes 端点路径段）
  let raToc = [];           // Navigation.toc 原树 [{label,href,subitems}]
  let raNotes = [];         // 当前书笔记（高亮恢复源；与抽屉同端点）
  let raAppliedCfi = {};    // 已高亮 CFI 集合（本书会话幂等，防重复包裹）
  let raTocBtn = null;
  let raTocPanelBuilt = false;
  let raTocPanelOpen = false;
  let raSelCfi = "";
  let raSelText = "";
  let raChipBuilt = false;

  /* ---------- 目录（TOC） ---------- */
  function ensureTocButton() {
    const ctl = $("epubCtl");
    if (!ctl || raTocBtn) return;
    raTocBtn = document.createElement("button");
    raTocBtn.type = "button";
    raTocBtn.className = "btn ghost btn-sm";
    raTocBtn.textContent = T("目录");
    raTocBtn.onclick = () => toggleTocPanel();
    ctl.appendChild(raTocBtn);
  }
  /* toc 树拍平（subitems 递归；hostile：null 项跳过、label 缺失回落 (untitled)——domain-music 同款字面量） */
  function flattenToc(items, depth, out) {
    (Array.isArray(items) ? items : []).forEach(it => {
      if (!it) return;
      out.push({
        label: (it.label != null && String(it.label) !== "") ? String(it.label) : "(untitled)",
        href: it.href != null ? String(it.href) : "",
        depth: depth
      });
      if (Array.isArray(it.subitems)) flattenToc(it.subitems, depth + 1, out);
    });
    return out;
  }
  /* 渲染（harness probes 直对象；box 空护栏；空树=EmptyState） */
  function renderReaderToc(box, tocItems) {
    if (!box) return;
    box.innerHTML = "";
    const flat = flattenToc(tocItems, 0, []);
    if (!flat.length) {
      EmptyState.show(box, { text: T("暂无目录") });
      return;
    }
    flat.forEach(item => {
      const row = document.createElement("div");
      row.className = "cm-row";
      const name = document.createElement("span");
      name.className = "cm-name";
      name.style.paddingLeft = (item.depth * 14) + "px";
      const jump = mkGhostSm(item.label, () => raDisplayToc(item));
      try { jump.title = item.href; } catch (e) { /* 无 title 属性时忽略 */ }
      name.appendChild(jump);
      row.appendChild(name);
      box.appendChild(row);
    });
  }
  /* 跳转：display(href)（Spine.get 支持 href/CFI/#id 三形态——bundle 实读）；异步失败可见 toast */
  function raDisplayToc(item) {
    if (!raRendition || !item || !item.href) return;
    toggleTocPanel(false);
    try {
      const p = raRendition.display(item.href);
      if (p && typeof p.catch === "function") p.catch(() => toast(T("目录跳转失败"), false));
    } catch (e) { toast(T("目录跳转失败"), false); }
  }
  function ensureTocPanel() {
    const vr = $("view-reader");
    if (!vr || raTocPanelBuilt) return;
    raTocPanelBuilt = true;
    try { vr.style.position = "relative"; } catch (e) { /* 无 style 时忽略 */ }
    const dr = document.createElement("div");
    dr.id = "readerTocDrawer";
    dr.style.cssText = "position:absolute;top:0;left:0;bottom:0;width:300px;max-width:80vw;background:var(--color-surface);border-right:1px solid var(--color-border);box-shadow:8px 0 24px rgba(0,0,0,.35);padding:12px;overflow:auto;z-index:39;display:none";
    const head = document.createElement("div");
    head.className = "form-row";
    head.style.cssText = "align-items:center;justify-content:space-between;margin-bottom:8px";
    const h = document.createElement("b");
    h.textContent = T("目录");
    const closeBtn = document.createElement("button");
    closeBtn.type = "button"; closeBtn.className = "btn ghost btn-sm"; closeBtn.textContent = T("关闭");
    closeBtn.onclick = () => toggleTocPanel(false);
    head.appendChild(h); head.appendChild(closeBtn);
    dr.appendChild(head);
    const list = document.createElement("div");
    list.id = "readerTocList";
    list.className = "cat-manage-tree";
    dr.appendChild(list);
    vr.appendChild(dr);
  }
  function toggleTocPanel(force) {
    ensureTocPanel();
    const dr = $("readerTocDrawer");
    if (!dr) return;
    raTocPanelOpen = (force != null) ? !!force : !raTocPanelOpen;
    try { dr.style.display = raTocPanelOpen ? "block" : "none"; } catch (e) { /* 忽略 */ }
    if (raTocPanelOpen) renderReaderToc($("readerTocList"), raToc);
  }

  /* ---------- 选中→高亮→笔记 ---------- */
  function ensureSelChip() {
    const area = $("epubArea");
    if (!area || raChipBuilt) return;
    raChipBuilt = true;
    try { area.style.position = "relative"; } catch (e) { /* 忽略 */ }
    const chip = document.createElement("div");
    chip.id = "readerSelChip";
    chip.style.cssText = "position:absolute;z-index:45;display:none;gap:6px;align-items:center;background:var(--color-surface);border:1px solid var(--color-border);border-radius:8px;box-shadow:0 4px 16px rgba(0,0,0,.35);padding:4px 6px";
    const noteBtn = document.createElement("button");
    noteBtn.type = "button"; noteBtn.className = "btn ghost btn-sm";
    noteBtn.textContent = T("高亮笔记");
    noteBtn.onclick = () => openSelNoteModal();
    const closeBtn = document.createElement("button");
    closeBtn.type = "button"; closeBtn.className = "btn ghost btn-sm"; closeBtn.textContent = "×";
    closeBtn.setAttribute("aria-label", T("关闭"));
    closeBtn.onclick = () => hideSelChip();
    chip.appendChild(noteBtn); chip.appendChild(closeBtn);
    area.appendChild(chip);
  }
  /* chip 定位：选区 rect → #epubArea 局部坐标（iframe 视口偏移换算；任何失败=区域顶部居中兜底） */
  function showSelChip(cfi) {
    ensureSelChip();
    const chip = $("readerSelChip");
    if (!chip) return;
    let left = -1, top = -1;
    try {
      const area = $("epubArea");
      const ifr = (area && area.querySelector) ? area.querySelector("iframe") : null;
      if (ifr && raRendition) {
        const rg = raRendition.getRange(cfi);
        const areaRect = area.getBoundingClientRect();
        const ifrRect = ifr.getBoundingClientRect();
        if (rg && typeof rg.getBoundingClientRect === "function") {
          const r = rg.getBoundingClientRect();
          left = Math.round(ifrRect.left - areaRect.left + r.left);
          top = Math.round(ifrRect.top - areaRect.top + r.top - 40);
        }
      }
    } catch (e) { /* 定位失败走兜底 */ }
    try {
      const area = $("epubArea");
      const areaW = (area && area.getBoundingClientRect) ? area.getBoundingClientRect().width : 0;
      if (left < 0 || top < 0) { left = Math.max(8, Math.round(areaW / 2 - 80)); top = 8; }
      const maxLeft = Math.max(8, areaW - 190);
      chip.style.left = Math.min(Math.max(8, left), maxLeft) + "px";
      chip.style.top = Math.max(4, top) + "px";
      chip.style.display = "flex";
    } catch (e) { /* 忽略 */ }
  }
  function hideSelChip() {
    const chip = $("readerSelChip");
    if (chip) { try { chip.style.display = "none"; } catch (e) { /* 忽略 */ } }
  }
  /* selected 事件（cfi range 串 + contents）：选区文本优先取活选区，失败回落 getRange().toString() */
  function onEpubSelected(cfiRange, contents) {
    const cfi = String(cfiRange || "");
    if (!cfi || !raRendition) return;
    raSelCfi = cfi;
    let txt = "";
    try {
      if (contents && contents.window && typeof contents.window.getSelection === "function") {
        txt = String(contents.window.getSelection() || "");
      }
    } catch (e) { /* 跨文档受限时走回落 */ }
    if (!txt) {
      try { const rg = raRendition.getRange(cfi); if (rg) txt = String(rg.toString() || ""); } catch (e) { /* 忽略 */ }
    }
    raSelText = txt.trim();
    showSelChip(cfi);
  }
  function openSelNoteModal() {
    const bodyEl = document.createElement("div");
    if (raSelText) {
      const lab1 = document.createElement("div");
      lab1.className = "msg"; lab1.style.marginBottom = "4px";
      lab1.textContent = T("选中文字");
      const pre = document.createElement("div");
      pre.style.cssText = "max-height:120px;overflow:auto;white-space:pre-wrap;border:1px solid var(--color-border);border-radius:6px;padding:6px;margin-bottom:8px";
      pre.textContent = raSelText;
      bodyEl.appendChild(lab1); bodyEl.appendChild(pre);
    }
    const lab2 = document.createElement("div");
    lab2.className = "msg"; lab2.style.marginBottom = "4px";
    lab2.textContent = T("批注（可选）");
    const ta = document.createElement("textarea");
    ta.rows = 4;
    ta.style.cssText = "width:100%;background:var(--color-pane);color:var(--color-ink2);border:1px solid var(--color-border);border-radius:var(--r-ctl);padding:6px";
    const hint = document.createElement("div");
    hint.className = "msg";
    hint.textContent = T("最多 10240 字符；保存后高亮选中文字");
    bodyEl.appendChild(lab2); bodyEl.appendChild(ta); bodyEl.appendChild(hint);
    Modal.open({
      title: T("高亮笔记"),
      bodyEl: bodyEl,
      actions: [
        { label: T("保存"), kind: "primary", onClick: () => saveSelNote(ta, hint) },
        { label: T("取消"), kind: "ghost", onClick: () => Modal.close() }
      ]
    });
  }
  /* 保存：text=选中文字+批注（\n\n 连接）；上限/空值口径与抽屉笔记同款（10240/非空）；成功→关模态+即刻高亮+抽屉刷新 */
  async function saveSelNote(ta, hint) {
    if (!raBookId || !raSelCfi) { hint.textContent = T("操作失败"); return; }
    const comment = (ta.value || "").trim();
    const text = [raSelText, comment].filter(Boolean).join("\n\n");
    if (!text) { hint.textContent = T("笔记正文不能为空"); return; }
    if (text.length > 10240) { hint.textContent = T("笔记过长（最多 10240 字符）"); return; }
    hint.textContent = "";
    const { resp, body } = await api("/api/books/" + encodeURIComponent(raBookId) + "/notes", {
      method: "POST",
      body: JSON.stringify({ position: raSelCfi, text: text })
    });
    if (resp.ok || resp.status === 201) {
      Modal.close();
      hideSelChip();
      toast(T("笔记已添加"));
      applyHighlight(raSelCfi);
      if (HX.reader && typeof HX.reader.loadReaderMarks === "function") HX.reader.loadReaderMarks();
    } else {
      hint.textContent = (body.message || T("操作失败")) + " (HTTP " + resp.status + ")";
    }
  }
  /* 高亮：getRange(CFI)→<mark> 包裹（surroundContents 拒跨节点→extract+reinsert 回落；再失败=放弃高亮，笔记已存） */
  function applyHighlight(cfiRange) {
    const cfi = String(cfiRange || "");
    if (!raRendition || !cfi) return false;
    if (raAppliedCfi[cfi]) return true;
    try {
      const rg = raRendition.getRange(cfi);
      if (!rg) return false; // 他章 CFI：getRange 只查 visible contents→跳过（翻页 relocated 重试）
      const doc = (rg.startContainer && rg.startContainer.ownerDocument) ||
        (rg.commonAncestorContainer && rg.commonAncestorContainer.ownerDocument);
      if (!doc || typeof doc.createElement !== "function") return false;
      const mark = doc.createElement("mark");
      mark.className = "hx-note-hl";
      mark.style.cssText = "background:rgba(250,204,21,.45);color:inherit;border-radius:2px;padding:0 1px";
      try { rg.surroundContents(mark); }
      catch (e) {
        try { const frag = rg.extractContents(); mark.appendChild(frag); rg.insertNode(mark); }
        catch (e2) { return false; }
      }
      raAppliedCfi[cfi] = true;
      return true;
    } catch (e) { return false; }
  }
  /* 恢复：已存笔记逐条 applyHighlight（幂等集防重复；失败静默——笔记在抽屉仍可达） */
  function restoreReaderHighlights() {
    if (!raRendition) return;
    (raNotes || []).forEach(nt => {
      if (nt && nt.position) { try { applyHighlight(String(nt.position)); } catch (e) { /* 单条失败不阻断 */ } }
    });
  }
  function onRaRelocated() {
    hideSelChip(); // 翻页：选区语境已失，动作条收起
    restoreReaderHighlights();
  }
  async function loadRaNotes() {
    raNotes = [];
    if (!raBookId) { restoreReaderHighlights(); return; }
    try {
      const { resp, body } = await api("/api/books/" + encodeURIComponent(raBookId) + "/notes");
      if (resp.ok && Array.isArray(body.data)) raNotes = body.data; // 信封纪律：body.data（fe-fm 教训）
    } catch (e) { /* 笔记拉取失败不阻断阅读（高亮恢复降级） */ }
    restoreReaderHighlights();
  }

  /* ---------- 入口（view-reader.js renderEpub 尾部一行钩子调用） ---------- */
  function onEpubReady(book, rendition, bookObj) {
    raRendition = rendition || null;
    raBookId = (bookObj && bookObj.id) ? String(bookObj.id) : "";
    raToc = [];
    raNotes = [];
    raAppliedCfi = {};
    raSelCfi = "";
    raSelText = "";
    hideSelChip();
    toggleTocPanel(false);
    if (!raRendition) return;
    ensureTocButton();
    try {
      raRendition.on("selected", onEpubSelected);
      raRendition.on("relocated", onRaRelocated);
    } catch (e) { /* 事件订阅失败不阻断阅读 */ }
    try {
      const navPromise = (book && book.loaded && book.loaded.navigation) ? book.loaded.navigation : Promise.resolve(null);
      navPromise.then(nav => {
        raToc = (nav && Array.isArray(nav.toc)) ? nav.toc : [];
        if (raTocPanelOpen) renderReaderToc($("readerTocList"), raToc);
      }).catch(() => { /* 无目录=空态（目录钮仍在，点开=暂无目录） */ });
    } catch (e) { /* 忽略 */ }
    loadRaNotes();
  }

  HX.readerAnnotate = Object.assign(HX.readerAnnotate || {}, {
    onEpubReady, renderReaderToc, restoreReaderHighlights,
  });
})();