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
    /* 2026-12-19 reader-redesign 批：目录抽屉开关导出供自定义右键菜单（HX.readerMenu）接线（既有函数导出，实现不动）。 */
    toggleTocPanel,
  });
})();

/* ===== 2026-12-19 reader-redesign 批：沉浸舞台 + 游戏风自定义右键菜单 + 排版/主题控制（HX.readerMenu） =====
 * 并入本文件原因：生产 ConsoleResources.ASSETS 白名单不含新 js 文件——动态 script 注入在生产取到 SPA 回退 HTML
 * （view-lms-list.js「死脚本」先例，ConsoleResources.java 40-42 行注）；本批禁编 index.html/后端 →
 * 任务书 §4 选项二「并入既有两文件」为唯一合规路径（≤800 行/文件）。
 * 调研支撑：.localdata/reader-redesign/research.md（NN/g 上下文菜单 10 条 / angel2 GDD 语义动作 / 起点读书与
 * Clip 深色模式 / 微信读书背景 / Kimi 游戏 UI / SEELE 视觉小说）+ .localdata/design-research/references.md §7
 * 阅读器（对标 Apple Books/微信读书/Kindle：排版控制/主题三档/点按中央唤工具条/批注/进度同步）。
 * 行为冻结：阅读/进度/书签链零改动——本段只加舞台类、右键屏蔽、菜单/HUD 与排版主题控件；
 * 新 DOM 一律 JS 构建、样式 <style> 注入（CSP style-src 'unsafe-inline' 合规）、命名空间 HX.readerMenu（R3）。 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  const RM_HUD_IDLE_MS = 2500; // HUD 自动隐藏：鼠标静止即隐（播放式口径；移动恢复——references.md §4 播放器同款）
  const RM_AUDIO_FORMATS = ["mp3", "m4a", "m4b"]; // view-reader.js READER_AUDIO_FORMATS 同集合（未导出，字面量同值）
  const RM_TXT_FORMATS = ["txt", "md"];           // 文本通道（renderTxt 同口径）
  const RM_THEME_EPUB = {                          // EPUB 内容面主题（themes.override body 级 !important——书内层硬色不覆盖=尽力口径，披露于回报）
    dark: { bg: "#12161f", ink: "#c9d2de" },      // 暗：低饱和深灰底非纯黑（references.md §7.2）
    sepia: { bg: "#f2e9d4", ink: "#4f4030" },     // 暖 sepia
    light: { bg: "#f6f7f9", ink: "#24292f" }      // 亮：灰白非纯白
  };
  let rmFmt = "", rmTheme = "dark", rmLh = 0, rmTxtPct = 100; // rmLh=0=书/系统默认（表 §7.1 行高 1.5–1.8）
  let rmMenuBuilt = false, rmOpen = false, rmHudTimer = null, rmBound = false, rmObsBuilt = false;

  /* ---------- 样式注入（规则全部作用域 #view-reader / #hxReaderMenu / .hx-rm-*；其它视图零影响） ---------- */
  function rmEnsureStyle() {
    if (document.getElementById("hxReaderMenuStyle")) return;
    const st = document.createElement("style");
    st.id = "hxReaderMenuStyle";
    st.textContent = [
      /* 沉浸舞台（暗=默认）：深色渐变暗角——微信读书「忌纯黑」+ Clip「背景灰度分层」（research.md 类别③） */
      "#view-reader.hx-stage{background:radial-gradient(1200px 720px at 50% 16%,#0e1730 0%,#0a1122 52%,#070c18 100%)}",
      "#view-reader.hx-stage #epubArea{background:#0a1120;border-color:#182741;box-shadow:inset 0 0 64px rgba(0,0,0,.45)}",
      "#view-reader.hx-stage #cbzArea img{box-shadow:0 8px 32px rgba(0,0,0,.5)}",
      "#view-reader.hx-stage #audioArea .card{max-width:760px;margin:0 auto}",
      /* 主题三档（暗/sepia/亮——references.md §7.2；作用域=阅读舞台面，应用全局 chrome 不在本批范围） */
      "#view-reader.hx-theme-sepia{background:radial-gradient(1200px 720px at 50% 16%,#2b2115 0%,#20180e 52%,#171008 100%)}",
      "#view-reader.hx-theme-sepia #epubArea{background:#efe6cf;border-color:#3a2f1d;box-shadow:inset 0 0 64px rgba(60,45,20,.35)}",
      "#view-reader.hx-theme-sepia #epubViewer pre{background:#efe6cf;color:#4a3b2a!important}",
      "#view-reader.hx-theme-sepia #audioArea .card{background:#f4ecd9;border-color:#3a2f1d;color:#4a3b2a}",
      "#view-reader.hx-theme-light{background:radial-gradient(1200px 720px at 50% 16%,#e9ebef 0%,#dfe2e8 52%,#d3d7de 100%)}",
      "#view-reader.hx-theme-light #epubArea{background:#f7f8fa;border-color:#b9c0cc;box-shadow:inset 0 0 64px rgba(30,40,60,.18)}",
      "#view-reader.hx-theme-light #epubViewer pre{background:#f7f8fa;color:#24292f!important}",
      "#view-reader.hx-theme-light #audioArea .card{background:#fbfcfd;border-color:#b9c0cc;color:#24292f}",
      /* 排版变量（txt/md 通道；!important 压 renderTxt 内联 font:inherit/color——内联无 !important 先例核验） */
      "#view-reader.hx-stage #epubViewer pre{font-size:var(--hx-rm-font,100%)!important;line-height:var(--hx-rm-lh,normal)!important}",
      /* HUD 自动隐藏：仅 opacity/transform——零布局位移（EPUB iframe 尺寸不变）；不改 pointer-events（点击/键盘/E2E 可达性不变） */
      "#view-reader.hx-stage .page-head{transition:opacity .18s ease,transform .18s ease}",
      "#view-reader.hx-hud-off .page-head{opacity:0;transform:translateY(-6px)}",
      "#view-reader.hx-hud-off{cursor:none}",
      /* 游戏风右键菜单：深色面板/圆角/阴影/悬停高亮——对齐既有 .dropdown 令牌系统（NN/g 规则5 一致性） */
      "#hxReaderMenu{position:fixed;z-index:90;min-width:208px;max-width:300px;max-height:72vh;overflow:auto;display:none;padding:6px;background:linear-gradient(180deg,#152138 0%,#101a2e 100%);border:1px solid #2b3d61;border-radius:10px;box-shadow:0 14px 36px rgba(0,0,0,.55)}",
      "#hxReaderMenu.hx-rm-on{display:block}",
      ".hx-rm-item{display:flex;width:100%;box-sizing:border-box;align-items:center;justify-content:space-between;gap:10px;background:none;border:0;border-radius:7px;color:var(--color-ink2,#e2e8f0);padding:8px 12px;font-size:13px;font-family:inherit;cursor:pointer;text-align:left}",
      '.hx-rm-item:hover:not([aria-disabled="true"]){background:var(--color-surface-hover,#1a2740);color:var(--color-ink,#fff)}',
      ".hx-rm-item:focus-visible{outline:1px solid var(--color-accent-soft,#7dd3fc);outline-offset:-1px}",
      '.hx-rm-item[aria-disabled="true"]{color:var(--color-ink3,#c3cedd);opacity:.45;cursor:default}',
      ".hx-rm-caret{font-size:11px;opacity:.7}",
      ".hx-rm-sub{display:none;margin:2px 0 2px 12px;border-left:2px solid #2b3d61;padding-left:6px}",
      ".hx-rm-item.hx-rm-expanded+.hx-rm-sub{display:block}",
      ".hx-rm-sep{border-top:1px solid #22314f;margin:5px 6px}"
    ].join("\n");
    const host = document.head || document.documentElement;
    if (host && typeof host.appendChild === "function") host.appendChild(st);
  }

  /* ---------- 菜单构建（每次开启重建——row-overflow 先例：带态项按当前数据重建，标签不过期） ---------- */
  function rmMenuDom() {
    if (rmMenuBuilt) return $("hxReaderMenu");
    rmMenuBuilt = true;
    const vr = $("view-reader");
    if (!vr || typeof vr.appendChild !== "function") return null;
    const m = document.createElement("div");
    m.id = "hxReaderMenu";
    m.setAttribute("role", "menu");
    m.setAttribute("aria-label", T("阅读器菜单"));
    vr.appendChild(m);
    return m;
  }
  function rmItem(label, opts) {
    const o = opts || {};
    const b = document.createElement("button");
    b.type = "button"; b.className = "hx-rm-item"; b.setAttribute("role", "menuitem");
    const lab = document.createElement("span"); lab.textContent = label; b.appendChild(lab);
    if (o.disabled) {
      b.setAttribute("aria-disabled", "true"); // NN/g 规则10：禁用态可感知（读屏+视觉）
      if (o.title) { try { b.title = o.title; } catch (e) {} }
    } else if (typeof o.fn === "function") {
      b.onclick = () => { closeMenu(); o.fn(); };
    }
    if (o.caret) {
      const c = document.createElement("span"); c.className = "hx-rm-caret"; c.textContent = "▸"; b.appendChild(c);
    }
    return b;
  }
  function rmToggleSub(btn) { if (btn && btn.classList) btn.classList.toggle("hx-rm-expanded"); }
  function rmIsEpub() { return rmFmt === "epub"; }
  function rmIsTxt() { return RM_TXT_FORMATS.indexOf(rmFmt) >= 0; }
  function rmIsAudio() { return RM_AUDIO_FORMATS.indexOf(rmFmt) >= 0; }

  function rmBuildMenu() {
    const m = rmMenuDom();
    if (!m) return null;
    m.innerHTML = "";
    const R = HX.reader || {};
    const isEpub = rmIsEpub(), isTxt = rmIsTxt(), isAudio = rmIsAudio();
    /* 目录：EPUB=既有目录抽屉（reader-annotate.toggleTocPanel）；有声书=既有章节数据+既有 jumpToPosition+复用抽屉；
       其余格式无章节结构=禁用（不造新功能——任务书 §2「仅当既有功能才入菜单」）。 */
    m.appendChild(rmItem(T("目录"), {
      disabled: !(isEpub || isAudio),
      title: (isEpub || isAudio) ? "" : T("该格式无章节/目录信息"),
      fn: () => { if (isEpub) rmOpenTocDrawer(); else rmOpenAudioToc(); }
    }));
    /* 书签 ▸：分组子菜单（NN/g 规则4：相关动作分组，无关全局动作不混入） */
    const bmBtn = rmItem(T("书签"), { caret: true });
    bmBtn.onclick = () => rmToggleSub(bmBtn);
    const bmSub = document.createElement("div"); bmSub.className = "hx-rm-sub";
    bmSub.appendChild(rmItem(T("添加当前位置"), { fn: () => { if (typeof R.addBookmarkAtCurrent === "function") R.addBookmarkAtCurrent(); } }));
    bmSub.appendChild(rmItem(T("书签列表"), { fn: () => { if (typeof R.toggleReaderDrawer === "function") R.toggleReaderDrawer(true); } }));
    m.appendChild(bmBtn); m.appendChild(bmSub);
    /* 笔记批注：开既有书签/笔记抽屉（笔记区含＋笔记/编辑/删除；EPUB 选中→高亮笔记流不变——表 §7.4 已有批注） */
    m.appendChild(rmItem(T("笔记批注"), { fn: () => { if (typeof R.toggleReaderDrawer === "function") R.toggleReaderDrawer(true); } }));
    /* 显示 ▸：排版控制+主题三档（表 §7.1/§7.2；行距/主题=lead 放行新增，字号=既有 epubFontStep 扩 txt 通道） */
    const dispBtn = rmItem(T("显示"), { caret: true });
    dispBtn.onclick = () => rmToggleSub(dispBtn);
    const dispSub = document.createElement("div"); dispSub.className = "hx-rm-sub";
    const typoOn = isEpub || isTxt;
    const typoOff = typoOn ? "" : T("该格式暂不支持排版调节");
    dispSub.appendChild(rmItem(T("字号增大"), { disabled: !typoOn, title: typoOff, fn: () => rmSetFontStep(10) }));
    dispSub.appendChild(rmItem(T("字号减小"), { disabled: !typoOn, title: typoOff, fn: () => rmSetFontStep(-10) }));
    dispSub.appendChild(rmItem(T("行距 ") + (rmLh ? String(rmLh) : T("默认")), { disabled: true, title: T("当前行距") }));
    dispSub.appendChild(rmItem(T("行距增大"), { disabled: !typoOn, title: typoOff, fn: () => rmSetLineHeight(1) }));
    dispSub.appendChild(rmItem(T("行距减小"), { disabled: !typoOn, title: typoOff, fn: () => rmSetLineHeight(-1) }));
    [["dark", T("主题：暗")], ["sepia", T("主题：sepia")], ["light", T("主题：亮")]].forEach(pair => {
      dispSub.appendChild(rmItem((rmTheme === pair[0] ? "✓ " : "") + pair[1], { fn: () => rmSetTheme(pair[0]) }));
    });
    m.appendChild(dispBtn); m.appendChild(dispSub);
    /* 全屏（沉浸阅读——angel2 GDD「允许沉浸式全屏」口径；切换文案） */
    m.appendChild(rmItem(rmFullscreenActive() ? T("退出全屏") : T("全屏"), { fn: rmToggleFullscreen }));
    /* 分隔线（既有 .menu-sep 视觉基线） */
    const sep = document.createElement("div"); sep.className = "hx-rm-sep"; m.appendChild(sep);
    /* 返回书架：与既有 goto-books 同口径（shell.js ACTIONS：location.hash = "#books"；表外 TV 规则3 单一返回路径） */
    m.appendChild(rmItem(T("返回书架"), { fn: () => { location.hash = "#books"; } }));
    return m;
  }

  function rmOpenTocDrawer() {
    if (HX.readerAnnotate && typeof HX.readerAnnotate.toggleTocPanel === "function") HX.readerAnnotate.toggleTocPanel(true);
  }
  /* 有声书目录：复用既有 #readerTocDrawer 组件 + 既有章节数据（__live.audioChapters）+ 既有 jumpToPosition（audio=秒）。
     toggleTocPanel(true) 先建抽屉并打开（渲染空目录态），随后以章节行覆写列表——全既有件接线，不新造跳转逻辑。 */
  function rmOpenAudioToc() {
    rmOpenTocDrawer();
    const list = $("readerTocList");
    if (!list) return;
    const chapters = (HX.reader && HX.reader.__live && HX.reader.__live.audioChapters) ? HX.reader.__live.audioChapters.get() : [];
    list.innerHTML = "";
    if (!chapters.length) {
      if (typeof EmptyState !== "undefined" && EmptyState && typeof EmptyState.show === "function") EmptyState.show(list, { text: T("无章节信息；按整段时间轴播放") });
      return;
    }
    chapters.forEach(ch => {
      if (!ch) return;
      const row = document.createElement("div"); row.className = "cm-row";
      const name = document.createElement("span"); name.className = "cm-name";
      const title = (ch.title != null && String(ch.title) !== "") ? String(ch.title) : T("章节 ") + ((ch.index || 0) + 1);
      const jump = mkGhostSm(title, () => {
        if (HX.reader && typeof HX.reader.jumpToPosition === "function") HX.reader.jumpToPosition(String(ch.startSeconds));
        if (HX.readerAnnotate && typeof HX.readerAnnotate.toggleTocPanel === "function") HX.readerAnnotate.toggleTocPanel(false);
      });
      name.appendChild(jump); row.appendChild(name); list.appendChild(row);
    });
  }

  function rmFullscreenActive() { try { return !!document.fullscreenElement; } catch (e) { return false; } }
  function rmToggleFullscreen() {
    const vr = $("view-reader");
    if (!vr) return;
    try {
      if (rmFullscreenActive()) {
        if (document.exitFullscreen) { const p = document.exitFullscreen(); if (p && typeof p.catch === "function") p.catch(() => {}); }
        return;
      }
      if (typeof vr.requestFullscreen === "function") {
        const p = vr.requestFullscreen();
        if (p && typeof p.catch === "function") p.catch(() => { toast(T("全屏不可用"), false); }); // R2：失败可见，禁静默
      } else {
        toast(T("全屏不可用"), false);
      }
    } catch (e) { toast(T("全屏不可用"), false); }
  }

  /* ---------- 排版与主题（表 §7.1/§7.2；EPUB=themes.override body 级，txt/md=CSS 变量；主题/行距跨书保持会话态） ---------- */
  function rmApplyEpubTypography() {
    try {
      const rend = (HX.reader && HX.reader.__live && HX.reader.__live.rendition) ? HX.reader.__live.rendition.get() : null;
      if (!rend || !rend.themes) return;
      const th = RM_THEME_EPUB[rmTheme] || RM_THEME_EPUB.dark;
      rend.themes.override("background-color", th.bg, true);
      rend.themes.override("color", th.ink, true);
      rend.themes.override("line-height", rmLh ? String(rmLh) : "", true); // 空串=removeProperty（bundle 实读 css() 语义）
    } catch (e) { /* override 失败不阻断阅读（书内层硬色本就不覆盖=尽力口径） */ }
  }
  function rmSetFontStep(delta) {
    const R = HX.reader || {};
    if (rmIsEpub()) { if (typeof R.epubFontStep === "function") R.epubFontStep(delta); return; } // 既有链（80–220 限幅在 epubFontStep 内）
    if (rmIsTxt()) {
      rmTxtPct = Math.max(80, Math.min(220, rmTxtPct + delta));
      const vr = $("view-reader");
      if (vr && vr.style && typeof vr.style.setProperty === "function") vr.style.setProperty("--hx-rm-font", rmTxtPct + "%");
    }
  }
  function rmSetLineHeight(delta) {
    const steps = [0, 1.5, 1.6, 1.7, 1.8]; // 0=默认；表 §7.1 行高 1.5–1.8
    let i = steps.indexOf(rmLh); if (i < 0) i = 0;
    i = Math.max(0, Math.min(steps.length - 1, i + delta));
    rmLh = steps[i];
    rmApplyEpubTypography();
    const vr = $("view-reader");
    if (vr && vr.style && typeof vr.style.setProperty === "function") vr.style.setProperty("--hx-rm-lh", rmLh ? String(rmLh) : "normal");
  }
  function rmSetTheme(name) {
    rmTheme = (name === "sepia" || name === "light") ? name : "dark";
    const vr = $("view-reader");
    if (vr && vr.classList) {
      vr.classList.remove("hx-theme-sepia", "hx-theme-light");
      if (rmTheme === "sepia") vr.classList.add("hx-theme-sepia");
      if (rmTheme === "light") vr.classList.add("hx-theme-light");
    }
    rmApplyEpubTypography();
  }

  /* ---------- 开启/关闭/定位（任务书 §2：光标处弹出+视口夹紧+Esc/外部点击关闭） ---------- */
  function openMenuAt(x, y) {
    rmEnsureStyle();
    const m = rmBuildMenu();
    if (!m) return;
    rmOpen = true;
    m.classList.add("hx-rm-on");
    let left = x || 0, top = y || 0;
    try {
      const vw = (typeof window !== "undefined" && window.innerWidth) || 1024;
      const vh = (typeof window !== "undefined" && window.innerHeight) || 768;
      const r = (typeof m.getBoundingClientRect === "function") ? m.getBoundingClientRect() : null;
      const mw = (r && r.width) || 220, mh = (r && r.height) || 320;
      left = Math.max(8, Math.min(left, vw - mw - 8));
      top = Math.max(8, Math.min(top, vh - mh - 8));
    } catch (e) { /* 定位失败=光标原坐标兜底 */ }
    m.style.left = left + "px";
    m.style.top = top + "px";
    rmPauseHud(); // 阻断层存在（angel2）→ HUD 暂停自动隐藏
    try { // NN/g 规则10：键盘可达——首个可用项获焦（Tab/Enter 导航）
      const first = (typeof m.querySelector === "function") ? m.querySelector(".hx-rm-item:not([aria-disabled])") : null;
      if (first && typeof first.focus === "function") first.focus();
    } catch (e) {}
  }
  function closeMenu() {
    if (!rmOpen) return;
    rmOpen = false;
    const m = $("hxReaderMenu");
    if (m && m.classList) m.classList.remove("hx-rm-on");
    rmResumeHud();
  }

  /* ---------- 右键屏蔽（任务书 §1：#view-reader 范围内 preventDefault；范围外=浏览器默认） ---------- */
  function rmOnContextMenu(ev) {
    const t = ev && ev.target;
    let inside = false;
    try { inside = !!(t && typeof t.closest === "function" && t.closest("#view-reader")); } catch (e) {}
    if (!inside) return;
    if (ev && typeof ev.preventDefault === "function") ev.preventDefault();
    const x = (ev && ev.clientX) || 0, y = (ev && ev.clientY) || 0;
    if (rmOpen) closeMenu(); // 再次右键=重定位重开（游戏口径）
    openMenuAt(x, y);
  }
  /* 同源 iframe（EPUB 渲染框 / HTML srcdoc 框）：父文档收不到 iframe 内事件——对 contentDocument 挂
     contextmenu 屏蔽 + 单击唤 HUD（表 §7.3 点按中央；选区/链接让位）。跨源/浏览器内置查看器（PDF）
     不可达——披露于回报（浏览器 chrome 层，非页面 DOM）。epub.js srcdoc/write 两形态 load 后文档稳定（bundle 实读）。 */
  function rmBlockIframeDoc(doc, ifr) {
    try {
      if (!doc || doc.__hxRmBlocked || typeof doc.addEventListener !== "function") return;
      doc.__hxRmBlocked = true;
      /* iframe 内事件不冒泡父文档——菜单须在此自开：光标坐标=iframe 视口坐标+iframe 元素父视口偏移（1:1 映射，scrolling=no） */
      doc.addEventListener("contextmenu", (ev) => {
        if (ev && typeof ev.preventDefault === "function") ev.preventDefault();
        try {
          const cx = (ev && ev.clientX) || 0, cy = (ev && ev.clientY) || 0;
          const r = (ifr && typeof ifr.getBoundingClientRect === "function") ? ifr.getBoundingClientRect() : null;
          if (rmOpen) closeMenu();
          openMenuAt(r ? r.left + cx : cx, r ? r.top + cy : cy);
        } catch (e) {}
      });
      doc.addEventListener("click", (ev) => {
        if (rmOpen) { closeMenu(); return; } // 菜单开启时点内容=关菜单（与父级 rmOnStageClick 同口径）
        const t = ev && ev.target;
        try { if (t && t.closest && t.closest("a")) return; } catch (e) {} // 链接导航优先
        try { const sel = doc.getSelection ? String(doc.getSelection()) : ""; if (sel) return; } catch (e) {} // 选区→批注流优先（表 §7.4）
        rmToggleHudByTap();
      });
    } catch (e) { /* 跨源文档：不可达不屏蔽 */ }
  }
  function rmBlockIframe(ifr) {
    try {
      if (!ifr || ifr.__hxRmBlocked) return;
      ifr.__hxRmBlocked = true;
      rmBlockIframeDoc(ifr.contentDocument, ifr); // 已就绪文档直接挂
      if (typeof ifr.addEventListener === "function") {
        ifr.addEventListener("load", () => { rmBlockIframeDoc(ifr.contentDocument, ifr); }); // srcdoc/write 完成后挂
      }
    } catch (e) { /* 跨源 frame：不可达不屏蔽 */ }
  }
  function rmScanIframes() {
    const vr = $("view-reader");
    if (!vr || typeof vr.querySelectorAll !== "function") return;
    let list = [];
    try { list = Array.prototype.slice.call(vr.querySelectorAll("iframe")); } catch (e) { return; }
    list.forEach(ifr => rmBlockIframe(ifr));
  }
  function rmEnsureIframeWatch() {
    if (rmObsBuilt || typeof MutationObserver === "undefined") return;
    rmObsBuilt = true;
    try {
      const obs = new MutationObserver(() => { rmScanIframes(); });
      const vr = $("view-reader");
      if (vr && typeof obs.observe === "function") obs.observe(vr, { childList: true, subtree: true });
    } catch (e) { /* 观察器不可用=仅一次性扫描兜底 */ }
  }

  /* ---------- HUD 播放式自动隐藏（任务书 §3：鼠标静止隐藏、移动恢复；阻断层=angel2 不隐藏） ---------- */
  function rmDrawerOpen() {
    const a = $("readerMarksDrawer"), b = $("readerTocDrawer");
    return !!(a && a.style && a.style.display === "block") || !!(b && b.style && b.style.display === "block");
  }
  function rmShowHud() {
    const vr = $("view-reader");
    if (vr && vr.classList) vr.classList.remove("hx-hud-off");
  }
  function rmClearHudTimer() { if (rmHudTimer) { try { clearTimeout(rmHudTimer); } catch (e) {} rmHudTimer = null; } }
  function rmScheduleHud() {
    rmClearHudTimer();
    try { rmHudTimer = setTimeout(rmHudTick, RM_HUD_IDLE_MS); } catch (e) { rmHudTimer = null; }
  }
  function rmHudTick() {
    rmHudTimer = null;
    const vr = $("view-reader");
    if (!vr || (vr.classList && vr.classList.contains("hide"))) return;
    if (rmOpen || rmDrawerOpen()) { rmScheduleHud(); return; } // 阻断层存在→不隐藏（angel2）
    if (vr.classList) vr.classList.add("hx-hud-off");
  }
  function rmPauseHud() { rmShowHud(); rmClearHudTimer(); }
  function rmResumeHud() { rmShowHud(); rmScheduleHud(); }
  function rmOnReaderPointer() { rmShowHud(); rmScheduleHud(); }
  /* 点按中央唤工具条（表 §7.3 Apple Books 翻页 signifier）：中央 40%×50% 区域单击（无选区）=HUD 显隐切换 */
  function rmVisibleArea() {
    const ids = ["epubArea", "cbzArea", "htmlArea", "audioArea", "pdfArea"];
    for (let i = 0; i < ids.length; i++) { const el = $(ids[i]); if (el && el.classList && !el.classList.contains("hide")) return el; }
    return null;
  }
  function rmToggleHudByTap() {
    const vr = $("view-reader");
    if (!vr || !vr.classList) return;
    if (vr.classList.contains("hx-hud-off")) { rmResumeHud(); return; } // 隐→显并重启闲置计时
    vr.classList.add("hx-hud-off"); rmClearHudTimer();                 // 显→隐（再次移动鼠标即恢复）
  }
  function rmOnStageClick(ev) {
    if (rmOpen) return; // 菜单开启时的首次外部点击=关菜单（document 监听），不叠加 HUD 切换
    const t = ev && ev.target;
    if (!t || typeof t.closest !== "function") return;
    if (t.closest(".page-head, #hxReaderMenu, #readerMarksDrawer, #readerTocDrawer, #audioArea, #epubCtl")) return;
    try { const sel = window.getSelection ? String(window.getSelection()) : ""; if (sel) return; } catch (e) {}
    const area = rmVisibleArea();
    if (!area || typeof area.getBoundingClientRect !== "function") return;
    const r = area.getBoundingClientRect();
    if (!r || !r.width || !r.height) return;
    const x = ((ev.clientX || 0) - r.left) / r.width;
    const y = ((ev.clientY || 0) - r.top) / r.height;
    if (x < 0.3 || x > 0.7 || y < 0.25 || y > 0.75) return; // 仅中央区域（表 §7.3）
    rmToggleHudByTap();
  }

  /* ---------- 全局接线（一次性；document 级三监听 + 阅读器指针/单击 + iframe 观察） ---------- */
  function rmBindOnce() {
    if (rmBound) return;
    rmBound = true;
    try { document.addEventListener("contextmenu", rmOnContextMenu); } catch (e) {}
    try {
      /* capture 阶段消费 Esc（angel2：活动层先返回、同一输入不送下层）；菜单未开=不消费，
         浏览器默认（Esc 退全屏等）保留。 */
      document.addEventListener("keydown", (ev) => {
        if (!rmOpen) return;
        if (ev && ev.key === "Escape") {
          if (ev && typeof ev.preventDefault === "function") ev.preventDefault();
          if (ev && typeof ev.stopPropagation === "function") ev.stopPropagation();
          closeMenu();
        }
      }, true);
    } catch (e) {}
    try {
      document.addEventListener("click", (ev) => { // 外部点击关闭（任务书 §2）
        if (!rmOpen) return;
        const m = $("hxReaderMenu");
        const t = ev && ev.target;
        try { if (m && t && (m === t || (typeof m.contains === "function" && m.contains(t)))) return; } catch (e) {}
        closeMenu();
      });
    } catch (e) {}
    try {
      const vr = $("view-reader");
      if (vr && typeof vr.addEventListener === "function") {
        vr.addEventListener("mousemove", rmOnReaderPointer);
        vr.addEventListener("mousedown", rmOnReaderPointer);
        vr.addEventListener("click", rmOnStageClick);
      }
    } catch (e) {}
    rmEnsureIframeWatch();
  }

  /* ---------- 入口（view-reader.js openReader/renderEpub 尾部一行钩子调用） ---------- */
  function onReaderOpen(b) {
    rmFmt = String((b && b.format) || "").toLowerCase();
    rmTxtPct = 100; // 字号每书重置（EPUB epubFontPct=120 重置同口径，view-reader.js openReader 既有）
    rmEnsureStyle();
    const vr = $("view-reader");
    if (vr && vr.classList) {
      vr.classList.add("hx-stage");
      if (rmTheme === "sepia") vr.classList.add("hx-theme-sepia");
      if (rmTheme === "light") vr.classList.add("hx-theme-light");
    }
    if (vr && vr.style && typeof vr.style.setProperty === "function") {
      vr.style.setProperty("--hx-rm-font", rmTxtPct + "%");
      vr.style.setProperty("--hx-rm-lh", rmLh ? String(rmLh) : "normal");
    }
    rmBindOnce();
    rmShowHud();
    rmScheduleHud();
    rmScanIframes(); // 初始扫描（pdfFrame 等先于开书存在）
  }
  function onRenditionReady() { rmApplyEpubTypography(); rmScanIframes(); }

  HX.readerMenu = Object.assign(HX.readerMenu || {}, {
    onReaderOpen, onRenditionReady, openMenuAt, closeMenu,
    rmSetFontStep, rmSetLineHeight, rmSetTheme, // 探针/菜单共用入口
    __live: {
      isMenuOpen: { get: () => rmOpen },
      theme: { get: () => rmTheme },
      lineHeight: { get: () => rmLh }
    }
  });
})();