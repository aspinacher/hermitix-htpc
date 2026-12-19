/* ===== js/view-reader.js — 阅读器视图（PDF/EPUB/字号/翻页/进度）
 * 2026-12-16 批1：自 app.js（4693 行）拆分——机械移动 + 指定修复（主册 §3/§6；归属见批1 manifest）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

let epubRendition = null;
let epubFontPct = 120;
function epubFontApply() {
  if (epubRendition && epubRendition.themes) {
    try { epubRendition.themes.fontSize(epubFontPct + "%"); } catch (e) {}
  }
  const info = $("epubFontInfo");
  if (info) info.textContent = epubFontPct + "%";
}
function epubFontStep(delta) {
  if (!epubRendition) { $("readerMsg").textContent = T("阅读器未就绪"); return; }
  epubFontPct = Math.max(80, Math.min(220, epubFontPct + delta));
  epubFontApply();
}
function epubPage(delta) {
  if (!epubRendition) return;
  try { delta < 0 ? epubRendition.prev() : epubRendition.next(); } catch (e) {}
}
/* ===== 2026-12-16 books-reader 批增量状态（BOO-04/BOO-11/BOO-21）=====
 * 行为冻结：EPUB 阅读链（epub.js 加载/relocated 进度/字号）不动——仅在 relocated 回调加一行记录 readerCurrentPos。 */
let readerCurrentPos = { format: "", position: "", percent: 0 };
let cbzPages = [];          // /pages 清单 [{index,name,size}]（服务端为序事实源）
let cbzEntryByName = {};    // 条目名 → JSZip entry
let cbzPageUrls = [];       // 逐页 blob URL 缓存（换书回收）
let cbzIndex = 0;
let cbzControlsBuilt = false;
let readerAreasBuilt = false;
const READER_AUDIO_FORMATS = ["mp3", "m4a", "m4b"];
function isReaderAudioFormat(fmt) { return READER_AUDIO_FORMATS.indexOf(fmt) >= 0; }
let audioEl = null;
let audioBlobUrl = "";
let audioDuration = 0;
let audioChapters = [];
let audioLastSaved = -1;
let audioPendingSeek = 0;
let audioActive = false;
let audioAreasBuilt = false;
function resetReaderExtras() {
  cbzPageUrls.forEach(u => { try { URL.revokeObjectURL(u); } catch (e) {} });
  cbzPageUrls = [];
  cbzPages = [];
  cbzEntryByName = {};
  cbzIndex = 0;
  audioActive = false;
  if (audioBlobUrl) { try { URL.revokeObjectURL(audioBlobUrl); } catch (e) {} audioBlobUrl = ""; }
  if (audioEl) { try { audioEl.pause(); } catch (e) {} try { audioEl.removeAttribute("src"); } catch (e) {} }
  audioDuration = 0;
  audioChapters = [];
  audioLastSaved = -1;
  audioPendingSeek = 0;
}
function ensureReaderAreas() {
  if (readerAreasBuilt) return;
  const vr = $("view-reader");
  if (!vr) return;
  readerAreasBuilt = true;
  const cbz = document.createElement("div");
  cbz.id = "cbzArea";
  cbz.classList.add("hide");
  vr.appendChild(cbz);
  const audio = document.createElement("div");
  audio.id = "audioArea";
  audio.classList.add("hide");
  vr.appendChild(audio);
  /* 第289轮·E2E红点修复配套：htmlArea（HTML 阅读 iframe 容器）——注入模式同 cbzArea/audioArea（新 UI JS 注入纪律）。 */
  const html = document.createElement("div");
  html.id = "htmlArea";
  html.classList.add("hide");
  vr.appendChild(html);
}
let currentBook = null;
async function openReader(b) {
  currentBook = b;
  epubRendition = null;
  epubFontPct = 120;
  readerCurrentPos = { format: "", position: "", percent: 0 };
  resetReaderExtras();
  const ctl0 = $("epubCtl"); if (ctl0) ctl0.classList.add("hide");
  location.hash = "#reader";
  show("reader");
  $("readerTitle").textContent = b.title + (b.author ? " · " + b.author : "");
  // 2026-12-16 books-reader 批：格式分发增量（pdf/epub 分支行为不变；cbz/audio 为新分支）
  const fmt = String(b.format || "").toLowerCase();
  // 2026-12-15：网页侧阅读改走同源转发 /content——dev01 实测 RustFS 对 presign 直链不回 CORS 头，
  // epub.js 的 XHR 跨源被浏览器拦截（audio/img/iframe 类标签不受限，故其余域无感）。
  // 2026-12-16：EPUB 不再走 blob URL——全站 CSP connect-src 'self' 不含 blob:，Chromium 对
  // blob: 的 fetch/XHR 一律拦截（对照实证：同一 blob 在 about:blank 可 fetch、/console 被拒），
  // epub.js 解包永远不完成（book 不 archived、无 iframe、无报错）。改为把 Blob 直接交给
  // ePub()：非字符串输入走 openEpub 分支，JSZip.loadAsync 原生吃 Blob，已实测渲染成功。
  // 第293轮更正（books-verify 实证）：iframe src=blob: 同样被 default-src 'self' 拦截（console 实证
  // 「Framing 'blob:…' violates default-src 'self'」）→ PDF 阅读器静默空白（既有缺陷）。PDF 改走
  // 同源 ?token= 直连通道（下）；blob 通道仅存为后端未就绪时的披露式回落。
  let url = "";
  let epubContent = null;
  /* 第293轮·PDF 直连通道（修复 blob iframe 被 default-src 'self' 拦致静默空白）：
     iframe src=同源带鉴权 URL /api/books/{id}/content?token=<会话 token>——media stream ?token= 鉴权先例
     （BookGuard 收 token 查询参数；iframe 无法附 Authorization 头，同源 URL+token 是 CSP 'self' 下唯一
     可直达 PDF 的通道）。先探测（GET 读首字节即中止，不整本下载）：
       探测 2xx → 直连可用 → pdfFrame 直载 content?token=；
       探测失败（后端未部署 ?token= 支持=401/异常）→ 回落既有 blob 通道 + toast 披露「PDF 直连通道未就绪」（禁静默）。 */
  let pdfDirect = false;
  if (fmt === "pdf") {
    pdfDirect = await probePdfDirectChannel(b.id);
    if (!pdfDirect) toast(T("PDF 直连通道未就绪"));
  }
  if (!pdfDirect) {
    try {
      const cr = await fetch("/api/books/" + b.id + "/content", { headers: { Authorization: "Bearer " + token } });
      if (!cr.ok) { $("readerMsg").textContent = T("取阅读内容失败 (HTTP ") + cr.status + ")"; return; }
      const blob = await cr.blob();
      if (fmt === "pdf") {
        if (readerBlobUrl) { try { URL.revokeObjectURL(readerBlobUrl); } catch (e) {} }
        readerBlobUrl = URL.createObjectURL(blob);
        url = readerBlobUrl;
      } else {
        epubContent = blob;
      }
    } catch (err) { $("readerMsg").textContent = T("取阅读内容失败"); return; }
  }
  const prog = await api("/api/books/" + b.id + "/progress");
  const saved = prog.body.data || {};
  // 第251轮：有书打开时隐藏空态引导
  const rEmpty = $("readerEmpty");
  if (rEmpty) rEmpty.classList.add("hide");
  ensureReaderAreas();
  $("pdfArea").classList.toggle("hide", fmt !== "pdf");
  /* 第284轮·E2E红点修复：txt 属后端 BookFormats 白名单（epub/pdf/cbz/txt/html/md），旧码无 txt 分支→落 epub 分支→
     JSZip 解不开纯文本→空白阅读器且无任何提示（静默失败）。txt 复用 epubArea 容器、纯文本渲染。
     第289轮·E2E红点修复（同族扩面）：html/md 同属白名单但旧码亦无分支→同落 epub 分支静默空白（books-full E2E 实证）；
     md 并入 txt 文本通道（前端无 markdown 渲染库，最小口径=可见渲染禁静默）；html 走 srcdoc iframe 通道（renderHtml；
     第289轮实证 blob: 框架被本站 CSP 拦截）。 */
  $("epubArea").classList.toggle("hide", fmt !== "epub" && fmt !== "txt" && fmt !== "md");
  const cbzAreaEl = $("cbzArea");
  if (cbzAreaEl) cbzAreaEl.classList.toggle("hide", fmt !== "cbz");
  const audioAreaEl = $("audioArea");
  if (audioAreaEl) audioAreaEl.classList.toggle("hide", !isReaderAudioFormat(fmt));
  const htmlAreaEl = $("htmlArea");
  if (htmlAreaEl) htmlAreaEl.classList.toggle("hide", fmt !== "html");
  if (fmt === "pdf") {
    const pct = Number(saved.percent) || 0;
    const pf = $("pdfFrame");
    // 第293轮·R2：iframe 加载失败态可见提示（禁静默）——加载错误时 readerMsg 披露。
    pf.onerror = () => { $("readerMsg").textContent = T("PDF 内容加载失败"); };
    pf.src = pdfDirect
      ? "/api/books/" + b.id + "/content?token=" + encodeURIComponent(token) + "#page=1"
      : url + "#page=1";
    $("readerMsg").textContent = pct > 0
      ? "已记录进度 " + pct + "%（PDF 页码跟踪待支持，本次从第 1 页打开）"
      : "";
    reportProgress(String(pct), pct);
  } else if (fmt === "cbz") {
    renderCbz(epubContent, saved);
  } else if (isReaderAudioFormat(fmt)) {
    renderAudioBook(b, epubContent, saved);
  } else if (fmt === "txt" || fmt === "md") {
    renderTxt(epubContent);
  } else if (fmt === "html") {
    renderHtml(epubContent);
  } else {
    renderEpub(epubContent, saved.position, saved.percent || 0);
  }
  // 2026-12-16 books-reader 批：书签/笔记侧抽屉（BOO-04）——全格式可用；PDF 无位置源，添加按钮禁用提示。
  ensureReaderDrawer();
  loadReaderMarks();
  /* 2026-12-19 reader-redesign 批：沉浸舞台+游戏风自定义右键菜单（HX.readerMenu——新代码并入 js/reader-annotate.js，
     生产 ASSETS 白名单不服务新 js 文件→动态注入=SPA 回退死脚本；详见 reader-annotate.js readerMenu 段头注）。
     一行钩子、阅读链零改动（renderEpub→readerAnnotate 钩子同形态；异常吞除不阻断开书）。 */
  if (HX.readerMenu && HX.readerMenu.onReaderOpen) { try { HX.readerMenu.onReaderOpen(b); } catch (e) {} }
}
/* 第293轮·PDF 直连通道探测：GET ?token= 同源通道，读首字节即 reader.cancel() 中止（不整本下载）。
   2xx=后端就绪（BookGuard 收 token 查询参数，先例=media stream ?token=）；
   其余（含 401=后端未部署 ?token= 支持）=未就绪 → 调用方回落 blob 通道 + toast 披露（禁静默）。 */
async function probePdfDirectChannel(bookId) {
  const u = "/api/books/" + bookId + "/content?token=" + encodeURIComponent(token);
  try {
    const cr = await fetch(u);
    if (!cr.ok) return false;
    try { if (cr.body) { const rd = cr.body.getReader(); await rd.read(); await rd.cancel(); } } catch (e) { /* 中止失败不影响就绪判定 */ }
    return true;
  } catch (e) { return false; }
}
/* 第284轮·E2E红点修复配套：纯文本渲染（txt）——epubArea 容器内 pre-wrap 直出，读取失败给可见提示（禁静默）。 */
async function renderTxt(blob) {
  const box = $("epubViewer");
  if (!box) return;
  box.innerHTML = "";
  box.style.height = ""; // 第312轮·X4：重置 renderEpub 设的 100%——txt/md PRE 走内容高度（auto），防前次 epub 的 100% 约束正文
  const pre = document.createElement("pre");
  pre.style.cssText = "white-space:pre-wrap;word-break:break-word;padding:16px 20px;margin:0;font:inherit;color:var(--color-ink2)";
  pre.textContent = T("加载中…");
  box.appendChild(pre);
  try {
    pre.textContent = await blob.text();
  } catch (e) {
    pre.textContent = T("取阅读内容失败");
  }
}
/* 第289轮·E2E红点修复配套：HTML 阅读渲染——srcdoc iframe 通道（第289轮实证：本站 CSP default-src 'self' 下
   blob: iframe 框架被拦截（console 实证「Framing 'blob:…' violates default-src 'self'」），srcdoc 通道对照实证
   可用且 contentDocument 同源可读；srcdoc 文档继承父 CSP——内嵌脚本不执行=安全面，静态书籍内容不受影响）。
   读取失败给可见提示（禁静默，同 renderTxt 口径）。 */
function renderHtml(blob) {
  const area = $("htmlArea");
  if (!area) return;
  area.innerHTML = "";
  const ifr = document.createElement("iframe");
  ifr.id = "htmlFrame";
  ifr.title = T("HTML 阅读");
  ifr.style.cssText = "width:100%;height:74vh;border:1px solid var(--color-border);border-radius:var(--r-ctl);background:#fff";
  ifr.onerror = () => { const msg = $("readerMsg"); if (msg) msg.textContent = T("HTML 内容加载失败"); };
  blob.text()
    .then((txt) => { ifr.srcdoc = txt; })
    .catch(() => { const msg = $("readerMsg"); if (msg) msg.textContent = T("HTML 内容加载失败"); });
  area.appendChild(ifr);
}
let epubBook = null;
let readerBlobUrl = ""; // PDF blob URL 生命周期（重开时回收）；EPUB 直传 Blob 不建 URL（2026-12-16 CSP 根因）
function renderEpub(content, cfi, percent) {
  // 2026-12-16：epub.js 为 UMD 构建，解包 EPUB 依赖外部 JSZip——缺 JSZip 时静默解包失败
  //（book.loaded 解析但 archive/package 为 null、无 iframe，阅读器白屏）。先加载 JSZip 再加载 epub.js。
  if (!window.JSZip) {
    const sj = document.createElement("script");
    sj.src = "/console/jszip.min.js";
    sj.onload = () => renderEpub(content, cfi, percent);
    sj.onerror = () => { $("readerMsg").textContent = T("阅读器组件加载失败，请刷新重试"); };
    document.head.appendChild(sj);
    return;
  }
  if (!window.ePub) {
    const s = document.createElement("script");
    s.src = "/console/epub.min.js";
    s.onload = () => renderEpub(content, cfi, percent);
    s.onerror = () => { $("readerMsg").textContent = T("阅读器组件加载失败，请刷新重试"); };
    document.head.appendChild(s);
    return;
  }
  if (epubBook) { try { epubBook.destroy(); } catch (e) {} }
  $("epubViewer").innerHTML = "";
  /* 第312轮·X4 修复（用户报障「epub 打开啥也看不见」）：epub.js iframe height:100% 在 #epubViewer auto 高度下坍缩为 0
     （内容已渲染但零高=白屏；307 轮前即存在，E2E 只查 iframe 存在未查高度故漏网）。#epubArea 有确定高度
     （index.html #epubArea height:calc(100vh-220px)）→ 给 #epubViewer height:100% 使 iframe 100% 有解析锚点。
     renderTxt 同步重置 auto（txt/md PRE 走内容高度，不占此高）。 */
  $("epubViewer").style.height = "100%";
  epubBook = ePub(content); // Blob 直传：非字符串输入走 openEpub，绕开 blob: URL 被 CSP 拦截的问题
  const rendition = epubBook.renderTo("epubViewer", { width: "100%", height: "100%" });
  epubRendition = rendition;
  const ctl = $("epubCtl"); if (ctl) ctl.classList.remove("hide");
  epubFontApply();
  if (cfi) rendition.display(cfi); else rendition.display();
  // 2026-12-16：进度百分比取自 locations.percentageFromLocation——locations 未生成时 total=0
  // 恒返 0（实证：跨章翻页百分比仍 0%，而 CFI 位置在变）。首次 relocated 时 spine 已就绪，
  // 由此触发生成（750 字符/段）；生成完成后回填当前页进度，其后翻页 relocated 自带真实百分比。
  let locationsReady = false;
  let lastCfi = "";
  rendition.on("relocated", loc => {
    lastCfi = loc.start.cfi;
    const pct = Math.round((loc.start.percentage || 0) * 100);
    readerCurrentPos = { format: "epub", position: loc.start.cfi, percent: pct };
    $("readerMsg").textContent = T("进度 ") + pct + "%";
    reportProgress(loc.start.cfi, pct);
    if (!locationsReady) {
      locationsReady = true;
      try {
        epubBook.locations.generate(750).then(() => {
          try {
            const p2 = Math.round((epubBook.locations.percentageFromCfi(lastCfi) || 0) * 100);
            $("readerMsg").textContent = T("进度 ") + p2 + "%";
            reportProgress(lastCfi, p2);
          } catch (e) {}
        }).catch(() => {});
      } catch (e) {}
    }
  });
  // 2026-12-17 其他域 P0 批：EPUB 目录导航 + 选中高亮→笔记增量（js/reader-annotate.js；仅事件订阅与控件增建，阅读/进度链零改动）
  if (HX.readerAnnotate && HX.readerAnnotate.onEpubReady) { try { HX.readerAnnotate.onEpubReady(epubBook, rendition, currentBook); } catch (e) {} }
  /* 2026-12-19 reader-redesign 批：rendition 就绪后套用主题/行距 override（HX.readerMenu.onRenditionReady；一行钩子，阅读链零改动）。 */
  if (HX.readerMenu && HX.readerMenu.onRenditionReady) { try { HX.readerMenu.onRenditionReady(); } catch (e) {} }
}
function reportProgress(position, percent) {
  if (!currentBook) return;
  api("/api/books/" + currentBook.id + "/progress", {
    method: "PUT", body: JSON.stringify({ position: String(position), percent: percent })
  });
}

/* ===== BOO-11 CBZ 渲染：/content 整本 blob + JSZip 分页（与 EPUB 同通道；img-src blob: CSP 合规）=====
 * 页面序以服务端 /pages 清单为事实源（index/name/size），JSZip 按名取条目 → 逐页 blob URL 懒加载。 */
function ensureJsZip(done) {
  if (window.JSZip) { done(); return; }
  const sj = document.createElement("script");
  sj.src = "/console/jszip.min.js";
  sj.onload = () => done();
  sj.onerror = () => { $("readerMsg").textContent = T("阅读器组件加载失败，请刷新重试"); };
  document.head.appendChild(sj);
}
async function renderCbz(blob, saved) {
  const bookId = currentBook ? currentBook.id : "";
  ensureJsZip(async () => {
    let d = {};
    try {
      const pr = await api("/api/books/" + bookId + "/pages");
      if (!pr.resp.ok) { $("readerMsg").textContent = T("页面清单加载失败 (HTTP ") + pr.resp.status + ")"; return; }
      d = pr.body.data || {};
    } catch (e) { $("readerMsg").textContent = T("页面清单加载失败"); return; }
    cbzPages = d.pages || [];
    const pageCount = d.pageCount || cbzPages.length;
    let zip = null;
    try { zip = await window.JSZip.loadAsync(blob); } catch (e) { $("readerMsg").textContent = T("CBZ 容器解析失败"); return; }
    cbzEntryByName = {};
    try { zip.forEach((rel, entry) => { if (entry && !entry.dir) cbzEntryByName[rel] = entry; }); } catch (e) {}
    if (!cbzPages.length) { $("readerMsg").textContent = T("CBZ 未找到页面图片"); return; }
    ensureCbzControls();
    const area = $("cbzArea");
    if (area) area.classList.remove("hide");
    let start = 0;
    const m = /^page:(\d+)$/.exec(String(saved && saved.position ? saved.position : ""));
    if (m) start = Math.min(Math.max(0, parseInt(m[1], 10) || 0), cbzPages.length - 1);
    cbzGoToPage(start, pageCount);
  });
}
function ensureCbzControls() {
  const area = $("cbzArea");
  if (!area || cbzControlsBuilt) return;
  cbzControlsBuilt = true;
  area.innerHTML = "";
  const bar = document.createElement("div");
  bar.className = "form-row";
  bar.style.cssText = "align-items:center;gap:8px;margin-bottom:8px";
  const prev = document.createElement("button");
  prev.type = "button"; prev.className = "btn ghost btn-sm"; prev.textContent = T("上一页");
  prev.onclick = () => cbzGoToPage(cbzIndex - 1);
  const next = document.createElement("button");
  next.type = "button"; next.className = "btn ghost btn-sm"; next.textContent = T("下一页");
  next.onclick = () => cbzGoToPage(cbzIndex + 1);
  const info = document.createElement("span");
  info.className = "msg";
  info.id = "cbzPageInfo";
  bar.appendChild(prev); bar.appendChild(next); bar.appendChild(info);
  const view = document.createElement("div");
  view.style.cssText = "text-align:center";
  const img = document.createElement("img");
  img.id = "cbzImage";
  img.alt = "";
  img.style.cssText = "max-width:100%;max-height:74vh;object-fit:contain";
  view.appendChild(img);
  area.appendChild(bar); area.appendChild(view);
}
async function cbzGoToPage(idx, totalOverride) {
  const total = totalOverride != null ? totalOverride : cbzPages.length;
  if (!total) return;
  cbzIndex = Math.min(Math.max(0, idx), total - 1);
  const page = cbzPages[cbzIndex];
  if (page) {
    let u = cbzPageUrls[cbzIndex];
    if (!u) {
      const entry = cbzEntryByName[page.name];
      if (entry) {
        try { const bl = await entry.async("blob"); u = URL.createObjectURL(bl); cbzPageUrls[cbzIndex] = u; } catch (e) {}
      }
    }
    const img = $("cbzImage");
    if (img && u) img.src = u;
  }
  const info = $("cbzPageInfo");
  if (info) info.textContent = T("第 ") + (cbzIndex + 1) + " / " + total + T(" 页");
  const pct = Math.round(((cbzIndex + 1) / total) * 100);
  readerCurrentPos = { format: "cbz", position: "page:" + cbzIndex, percent: pct };
  reportProgress("page:" + cbzIndex, pct);
}
/* ===== BOO-21 有声书：audio 元素 + 章节跳转 + 时间轴进度（position=秒，复用 PUT /progress）=====
 * 字节通道：同源 /content blob → objectURL（CSP default-src 'self' 不含跨源 media；blob 继承页面 origin，
 * 与 view-reader 既有 iframe-blob 实证同通道）。探测失败（502）不阻断播放——整本时间轴仍可播。 */
async function renderAudioBook(b, blob, saved) {
  ensureAudioAreas();
  const area = $("audioArea");
  if (area) area.classList.remove("hide");
  audioPendingSeek = Math.max(0, parseInt(String(saved && saved.position ? saved.position : ""), 10) || 0);
  if (!audioEl) { $("readerMsg").textContent = T("有声书播放器初始化失败"); return; }
  if (!audioBlobUrl && blob) {
    try { audioBlobUrl = URL.createObjectURL(blob); } catch (e) {}
  }
  audioActive = true;
  if (audioBlobUrl) {
    try { audioEl.src = audioBlobUrl; } catch (e) {}
    try { audioEl.load(); } catch (e) {}
  } else {
    $("readerMsg").textContent = T("取有声书内容失败");
  }
  loadAudioChapters(b);
}
function ensureAudioAreas() {
  if (audioAreasBuilt) return;
  const area = $("audioArea");
  if (!area) return;
  audioAreasBuilt = true;
  area.innerHTML = "";
  const card = document.createElement("div");
  card.className = "card";
  const h = document.createElement("h2");
  h.textContent = T("有声书播放");
  audioEl = document.createElement("audio");
  audioEl.controls = true;
  audioEl.style.cssText = "width:100%;margin:8px 0";
  audioEl.addEventListener("loadedmetadata", onAudioMeta);
  audioEl.addEventListener("timeupdate", onAudioTime);
  audioEl.addEventListener("ended", () => saveAudioProgress(true));
  audioEl.addEventListener("pause", () => saveAudioProgress(false));
  audioEl.addEventListener("seeked", () => saveAudioProgress(false));
  const info = document.createElement("div");
  info.className = "msg";
  info.id = "audioInfo";
  const chs = document.createElement("div");
  chs.id = "audioChapters";
  chs.className = "cat-manage-tree";
  card.appendChild(h); card.appendChild(audioEl); card.appendChild(info); card.appendChild(chs);
  area.appendChild(card);
}
function onAudioMeta() {
  if (!audioEl) return;
  audioDuration = isFinite(audioEl.duration) ? audioEl.duration : 0;
  if (audioPendingSeek > 0 && audioPendingSeek < audioDuration) {
    try { audioEl.currentTime = audioPendingSeek; } catch (e) {}
  }
  audioPendingSeek = 0;
  updateAudioInfo();
}
function onAudioTime() {
  if (!audioEl || !audioActive) return;
  const t = audioEl.currentTime || 0;
  readerCurrentPos = { format: "audio", position: String(Math.floor(t)), percent: audioDuration ? Math.round((t / audioDuration) * 100) : 0 };
  updateAudioInfo();
  highlightAudioChapter(t);
  if (Math.floor(t) - audioLastSaved >= 5) saveAudioProgress(false);
}
function saveAudioProgress(force) {
  if (!currentBook || !audioEl || !audioActive) return;
  const t = Math.floor(audioEl.currentTime || 0);
  if (!force && t === audioLastSaved) return;
  audioLastSaved = t;
  const pct = audioDuration ? Math.round((t / audioDuration) * 100) : 0;
  reportProgress(String(t), pct);
}
function updateAudioInfo() {
  const info = $("audioInfo");
  if (!info || !audioEl) return;
  info.textContent = fmtClock(audioEl.currentTime || 0) + " / " + fmtClock(audioDuration);
}
function fmtClock(sec) {
  const s = Math.max(0, Math.floor(Number(sec) || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = s % 60;
  return (h > 0 ? h + ":" : "") + String(m).padStart(2, "0") + ":" + String(ss).padStart(2, "0");
}
async function loadAudioChapters(b) {
  audioChapters = [];
  const box = $("audioChapters");
  if (!box) return;
  box.textContent = T("章节加载中…");
  let d = null;
  try {
    const r = await api("/api/books/" + b.id + "/chapters");
    if (r.resp.ok) d = r.body.data || {};
  } catch (e) {}
  if (!d) { box.textContent = ""; return; } // 探测失败不阻断整本播放
  audioChapters = d.chapters || [];
  if (d.durationSeconds != null && !audioDuration) audioDuration = Number(d.durationSeconds) || 0;
  renderAudioChapterList();
}
function renderAudioChapterList() {
  const box = $("audioChapters");
  if (!box) return;
  box.innerHTML = "";
  if (!audioChapters.length) {
    EmptyState.show(box, { text: T("无章节信息；按整段时间轴播放") });
    return;
  }
  audioChapters.forEach(ch => {
    const row = document.createElement("div");
    row.className = "cm-row";
    row.setAttribute("data-chap", String(ch.index));
    const name = document.createElement("span");
    name.className = "cm-name";
    const title = (ch.title != null && String(ch.title) !== "") ? String(ch.title) : T("章节 ") + ((ch.index || 0) + 1);
    name.textContent = title + " · " + fmtClock(ch.startSeconds);
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("跳转"), () => {
      if (!audioEl) return;
      try { audioEl.currentTime = Number(ch.startSeconds) || 0; audioEl.play(); } catch (e) {}
    }));
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
  });
  highlightAudioChapter(audioEl ? (audioEl.currentTime || 0) : 0);
}
function highlightAudioChapter(t) {
  const box = $("audioChapters");
  if (!box || !box.querySelectorAll) return;
  let rows = [];
  try { rows = Array.prototype.slice.call(box.querySelectorAll(".cm-row")); } catch (e) { return; }
  rows.forEach(r => {
    const idx = Number(r.getAttribute("data-chap"));
    const ch = audioChapters[idx];
    const active = ch && t >= (ch.startSeconds || 0) && (ch.endSeconds == null || t < ch.endSeconds);
    r.classList.toggle("playing", !!active);
  });
}
/* ===== BOO-04 书签/笔记侧抽屉（全格式；跳转锚：EPUB=CFI / CBZ=页码 / 有声书=秒）=====
 * 位置源=readerCurrentPos（epub relocated 一行记录 / cbz 翻页 / audio timeupdate）；PDF 无位置源→添加禁用提示。 */
let readerDrawerBuilt = false;
let readerDrawerOpen = false;
let readerMarks = { bookmarks: [], notes: [] };
const readerMarkBoxes = { bm: null, nt: null };
function ensureReaderDrawer() {
  const vr = $("view-reader");
  if (!vr || readerDrawerBuilt) return;
  readerDrawerBuilt = true;
  try { vr.style.position = "relative"; } catch (e) {}
  const toggle = document.createElement("button");
  toggle.type = "button";
  toggle.className = "btn ghost btn-sm";
  toggle.textContent = T("书签/笔记");
  toggle.onclick = () => toggleReaderDrawer();
  let actions = null;
  try { actions = vr.querySelector(".page-actions"); } catch (e) {}
  if (actions && actions.appendChild) actions.appendChild(toggle);
  const dr = document.createElement("div");
  dr.id = "readerMarksDrawer";
  dr.style.cssText = "position:absolute;top:0;right:0;bottom:0;width:320px;max-width:85vw;background:var(--color-surface);border-left:1px solid var(--color-border);box-shadow:-8px 0 24px rgba(0,0,0,.35);padding:12px;overflow:auto;z-index:40;display:none";
  const head = document.createElement("div");
  head.className = "form-row";
  head.style.cssText = "align-items:center;justify-content:space-between;margin-bottom:8px";
  const h = document.createElement("b");
  h.textContent = T("书签/笔记");
  const closeBtn = document.createElement("button");
  closeBtn.type = "button"; closeBtn.className = "btn ghost btn-sm"; closeBtn.textContent = T("关闭");
  closeBtn.onclick = () => toggleReaderDrawer(false);
  head.appendChild(h); head.appendChild(closeBtn);
  dr.appendChild(head);
  readerMarkBoxes.bm = buildMarkSection(dr, T("书签"), T("＋书签"), () => addBookmarkAtCurrent());
  readerMarkBoxes.nt = buildMarkSection(dr, T("笔记"), T("＋笔记"), () => addNoteAtCurrent());
  vr.appendChild(dr);
}
function buildMarkSection(parent, titleText, addLabel, onAdd) {
  const wrap = document.createElement("div");
  wrap.style.marginBottom = "14px";
  const bar = document.createElement("div");
  bar.className = "form-row";
  bar.style.cssText = "align-items:center;justify-content:space-between;margin-bottom:6px";
  const h = document.createElement("b");
  h.textContent = titleText;
  const add = document.createElement("button");
  add.type = "button"; add.className = "btn ghost btn-sm"; add.textContent = addLabel;
  add.onclick = onAdd;
  bar.appendChild(h); bar.appendChild(add);
  const list = document.createElement("div");
  list.className = "cat-manage-tree";
  wrap.appendChild(bar); wrap.appendChild(list);
  parent.appendChild(wrap);
  return list;
}
function toggleReaderDrawer(force) {
  const dr = $("readerMarksDrawer");
  if (!dr) return;
  readerDrawerOpen = (force != null) ? !!force : !readerDrawerOpen;
  try { dr.style.display = readerDrawerOpen ? "block" : "none"; } catch (e) {}
  if (readerDrawerOpen) renderReaderMarks();
}
async function loadReaderMarks() {
  readerMarks = { bookmarks: [], notes: [] };
  if (!currentBook) { renderReaderMarks(); return; }
  const id = currentBook.id;
  let bm = null, nt = null;
  try { bm = await api("/api/books/" + id + "/bookmarks"); } catch (e) {}
  try { nt = await api("/api/books/" + id + "/notes"); } catch (e) {}
  if (bm && bm.resp.ok && Array.isArray(bm.body.data)) readerMarks.bookmarks = bm.body.data;
  if (nt && nt.resp.ok && Array.isArray(nt.body.data)) readerMarks.notes = nt.body.data;
  renderReaderMarks();
}
function renderReaderMarks() {
  renderBookmarkList();
  renderNoteList();
}
function markPositionShort(pos) {
  const s = String(pos || "");
  return s.length > 28 ? s.slice(0, 28) + "…" : s;
}
function renderBookmarkList() {
  const box = readerMarkBoxes.bm;
  if (!box) return;
  box.innerHTML = "";
  const list = readerMarks.bookmarks || [];
  if (!list.length) {
    EmptyState.show(box, { text: T("暂无书签；在当前阅读位置点「＋书签」添加") });
    return;
  }
  list.forEach(mk => {
    const row = document.createElement("div");
    row.className = "cm-row";
    const name = document.createElement("span");
    name.className = "cm-name";
    const jump = mkGhostSm(mk.label ? String(mk.label) : T("书签 · ") + markPositionShort(mk.position), () => jumpToPosition(mk.position));
    try { jump.title = String(mk.position || ""); } catch (e) {}
    name.appendChild(jump);
    if (mk.label) {
      const s = document.createElement("span");
      s.style.cssText = "color:var(--color-ink3);margin-left:6px";
      s.textContent = markPositionShort(mk.position);
      name.appendChild(s);
    }
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("删除"), async () => {
      if (!(await Dialog.confirm({ message: T("删除书签「") + (mk.label || markPositionShort(mk.position)) + T("」？"), danger: true }))) return;
      const r = await api("/api/books/" + currentBook.id + "/bookmarks/" + encodeURIComponent(mk.id), { method: "DELETE" });
      if (r.resp.ok || r.resp.status === 204) { toast(T("已删除")); loadReaderMarks(); }
      else toast((r.body.message || T("删除失败")) + " (HTTP " + r.resp.status + ")", false);
    }));
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
  });
}
function renderNoteList() {
  const box = readerMarkBoxes.nt;
  if (!box) return;
  box.innerHTML = "";
  const list = readerMarks.notes || [];
  if (!list.length) {
    EmptyState.show(box, { text: T("暂无笔记；在当前阅读位置点「＋笔记」添加") });
    return;
  }
  list.forEach(nt => {
    const row = document.createElement("div");
    row.className = "cm-row";
    const name = document.createElement("span");
    name.className = "cm-name";
    const text = String(nt.text || "");
    const jump = mkGhostSm(text.length > 40 ? text.slice(0, 40) + "…" : (text || T("笔记")), () => jumpToPosition(nt.position));
    try { jump.title = text; } catch (e) {}
    name.appendChild(jump);
    const ops = document.createElement("span");
    ops.className = "cm-ops";
    ops.appendChild(mkGhostSm(T("编辑"), () => openNoteEditor(nt)));
    ops.appendChild(mkGhostSm(T("删除"), async () => {
      if (!(await Dialog.confirm({ message: T("删除笔记「") + (text.length > 24 ? text.slice(0, 24) + "…" : text) + T("」？"), danger: true }))) return;
      const r = await api("/api/books/" + currentBook.id + "/notes/" + encodeURIComponent(nt.id), { method: "DELETE" });
      if (r.resp.ok || r.resp.status === 204) { toast(T("已删除")); loadReaderMarks(); }
      else toast((r.body.message || T("删除失败")) + " (HTTP " + r.resp.status + ")", false);
    }));
    row.appendChild(name); row.appendChild(ops);
    box.appendChild(row);
  });
}
async function addBookmarkAtCurrent() {
  if (!currentBook) return;
  if (!readerCurrentPos.position) { toast(T("当前书籍无位置信息，无法添加书签（PDF 页码跟踪待支持）"), false); return; }
  const label = await Dialog.prompt({ title: T("添加书签"), label: T("书签标签（可选，最多 255 字符）："), value: "" });
  if (label == null) return;
  const trimmed = label.trim();
  if (trimmed.length > 255) { toast(T("标签过长（最多 255 字符）"), false); return; }
  const { resp, body } = await api("/api/books/" + currentBook.id + "/bookmarks", {
    method: "POST",
    body: JSON.stringify({ position: readerCurrentPos.position, label: trimmed || null })
  });
  if (resp.ok || resp.status === 201) {
    toast(trimmed ? T("书签已添加：") + trimmed : T("书签已添加"));
    loadReaderMarks();
  } else {
    toast((body.message || T("书签添加失败")) + " (HTTP " + resp.status + ")", false);
  }
}
function addNoteAtCurrent() {
  if (!currentBook) return;
  if (!readerCurrentPos.position) { toast(T("当前书籍无位置信息，无法添加笔记（PDF 页码跟踪待支持）"), false); return; }
  openNoteEditor(null);
}
function openNoteEditor(note) {
  const bodyEl = document.createElement("div");
  const ta = document.createElement("textarea");
  ta.rows = 6;
  ta.style.cssText = "width:100%;background:var(--color-pane);color:var(--color-ink2);border:1px solid var(--color-border);border-radius:var(--r-ctl);padding:6px";
  ta.value = note ? String(note.text || "") : "";
  const hint = document.createElement("div");
  hint.className = "msg";
  hint.textContent = T("最多 10240 字符；锚定当前阅读位置");
  bodyEl.appendChild(ta);
  bodyEl.appendChild(hint);
  Modal.open({
    title: note ? T("编辑笔记") : T("添加笔记"),
    bodyEl: bodyEl,
    actions: [
      { label: T("保存"), kind: "primary", onClick: () => saveNote(note, ta, hint) },
      { label: T("取消"), kind: "ghost", onClick: () => Modal.close() }
    ]
  });
}
async function saveNote(note, ta, hint) {
  if (!currentBook) return;
  const t = (ta.value || "").trim();
  if (!t) { hint.textContent = T("笔记正文不能为空"); return; }
  if (t.length > 10240) { hint.textContent = T("笔记过长（最多 10240 字符）"); return; }
  hint.textContent = "";
  const url = "/api/books/" + currentBook.id + "/notes" + (note ? "/" + encodeURIComponent(note.id) : "");
  const method = note ? "PUT" : "POST";
  const payload = note ? { text: t } : { position: readerCurrentPos.position, text: t };
  const { resp, body } = await api(url, { method: method, body: JSON.stringify(payload) });
  if (resp.ok || resp.status === 201) {
    Modal.close();
    toast(note ? T("笔记已更新") : T("笔记已添加"));
    loadReaderMarks();
  } else {
    hint.textContent = (body.message || T("保存失败")) + " (HTTP " + resp.status + ")";
  }
}
function jumpToPosition(position) {
  const pos = String(position || "");
  if (!pos) return;
  const fmt = readerCurrentPos.format || (currentBook ? String(currentBook.format || "").toLowerCase() : "");
  if (fmt === "epub" && epubRendition) {
    try { epubRendition.display(pos); return; } catch (e) {}
  }
  if (fmt === "cbz") {
    const m = /^page:(\d+)$/.exec(pos);
    if (m) { cbzGoToPage(parseInt(m[1], 10) || 0); return; }
  }
  if (fmt === "audio" && audioEl) {
    const sec = Number(pos);
    if (isFinite(sec)) { try { audioEl.currentTime = sec; } catch (e) {} return; }
  }
  toast(T("当前模式下无法跳转到该位置"), false);
}

  HX.reader = Object.assign(HX.reader || {}, {
    epubFontApply, epubFontStep, epubPage, openReader,
    renderEpub, reportProgress,
    renderCbz, renderAudioBook, jumpToPosition, toggleReaderDrawer, loadReaderMarks,
    /* 2026-12-19 reader-redesign 批：书签/笔记当前位置入口导出供自定义右键菜单（HX.readerMenu）接线（既有函数导出，实现不动）。 */
    addBookmarkAtCurrent, addNoteAtCurrent,
    __live: {
      readerCurrentPos: { get: () => readerCurrentPos },
      /* 2026-12-19 reader-redesign 批：有声书章节清单导出（菜单「目录」项复用既有章节数据+既有 jumpToPosition 接线）。 */
      audioChapters: { get: () => audioChapters },
      /* 2026-12-19 reader-redesign 批：rendition 实例导出（菜单主题/行距经 themes.override 接线；只读 getter）。 */
      rendition: { get: () => epubRendition }
    }
  });
})();
