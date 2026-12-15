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
let currentBook = null;
async function openReader(b) {
  currentBook = b;
  epubRendition = null;
  epubFontPct = 120;
  const ctl0 = $("epubCtl"); if (ctl0) ctl0.classList.add("hide");
  location.hash = "#reader";
  show("reader");
  $("readerTitle").textContent = b.title + (b.author ? " · " + b.author : "");
  // 2026-12-15：网页侧阅读改走同源转发 /content——dev01 实测 RustFS 对 presign 直链不回 CORS 头，
  // epub.js 的 XHR 跨源被浏览器拦截（audio/img/iframe 类标签不受限，故其余域无感）。
  // 2026-12-16：EPUB 不再走 blob URL——全站 CSP connect-src 'self' 不含 blob:，Chromium 对
  // blob: 的 fetch/XHR 一律拦截（对照实证：同一 blob 在 about:blank 可 fetch、/console 被拒），
  // epub.js 解包永远不完成（book 不 archived、无 iframe、无报错）。改为把 Blob 直接交给
  // ePub()：非字符串输入走 openEpub 分支，JSZip.loadAsync 原生吃 Blob，已实测渲染成功。
  // iframe src=blob 不受该 CSP 拦截（对照实证 onload 正常），PDF 路径保留 blob URL。
  let url = "";
  let epubContent = null;
  try {
    const cr = await fetch("/api/books/" + b.id + "/content", { headers: { Authorization: "Bearer " + token } });
    if (!cr.ok) { $("readerMsg").textContent = T("取阅读内容失败 (HTTP ") + cr.status + ")"; return; }
    const blob = await cr.blob();
    if (b.format === "pdf") {
      if (readerBlobUrl) { try { URL.revokeObjectURL(readerBlobUrl); } catch (e) {} }
      readerBlobUrl = URL.createObjectURL(blob);
      url = readerBlobUrl;
    } else {
      epubContent = blob;
    }
  } catch (err) { $("readerMsg").textContent = T("取阅读内容失败"); return; }
  const prog = await api("/api/books/" + b.id + "/progress");
  const saved = prog.body.data || {};
  // 第251轮：有书打开时隐藏空态引导
  const rEmpty = $("readerEmpty");
  if (rEmpty) rEmpty.classList.add("hide");
  $("pdfArea").classList.toggle("hide", b.format !== "pdf");
  $("epubArea").classList.toggle("hide", b.format !== "epub");
  if (b.format === "pdf") {
    const pct = Number(saved.percent) || 0;
    $("pdfFrame").src = url + "#page=1";
    $("readerMsg").textContent = pct > 0
      ? "已记录进度 " + pct + "%（PDF 页码跟踪待支持，本次从第 1 页打开）"
      : "";
    reportProgress(String(pct), pct);
  } else {
    renderEpub(epubContent, saved.position, saved.percent || 0);
  }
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
}
function reportProgress(position, percent) {
  if (!currentBook) return;
  api("/api/books/" + currentBook.id + "/progress", {
    method: "PUT", body: JSON.stringify({ position: String(position), percent: percent })
  });
}

  HX.reader = Object.assign(HX.reader || {}, {
    epubFontApply, epubFontStep, epubPage, openReader,
    renderEpub, reportProgress,
  });
})();
