/* ===== js/photo-viewer.js — 第281轮·照片查看器（专用全视口灯箱）=====
 * 用户口径：「点了图片之后图片应该放大展示而不是变暗 在中间一点点的位置」——
 * 旧路径 showDetail 把图塞共享模态（62% 暗遮罩 + 720px 小面板 + 56vh 小图，头部标题占位致视觉偏上）。
 * 本文件承接渲染层：近黑全视口（rgba(0,0,0,.92)）+ 图片主角化（max 94vw×88vh object-fit:contain，flex 真居中）+
 * 极简浮层 chrome（✕关闭 / ‹›前后 / 底部计数+文件名 / 批注开关），chrome 一律 absolute 不占布局（图片始终真正居中）。
 * 共享模态（.modal/.modal-mask/.modal-panel/openModal）由相册密码/pickAlbumDialog/pickCatDialog/注释模态/属性面板共用——本批零改动；
 * 查看器为独立 DOM 层 #photoViewer（index.html 静态，z-index:70 高于 topbar 20/toast 60/slideshow 55）。
 * 键盘：开启时挂 keydown（Esc 关闭 / ←→ 前后，复用 HX.photos.lbGo 的 LB_LIST 语义），关闭时卸（防泄漏）；
 * 与 app.js 全局 Esc→closeModal（共享模态隐藏时 no-op）、灯箱方向键（仅 #modal 可见时生效）、放映 SS.onKey（仅 SS 活跃时挂载）均不冲突。
 * JXL/HEIC 回落复用 HX.photos.photoPreviewNode("modal") 形态（暗色变体覆盖同放映 slideshow 先例）。
 * IIFE + window.HX 命名空间（四件套接线先例=row-overflow/view-mode 批：ASSETS + script 表 + app.js 别名 + harness probes）。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  let PV_OPEN = false;
  let PV_LAST_FOCUS = null;
  let PV_REQ_TOKEN = 0; /* 请求序号：快速切图时旧图/旧回落块不得覆盖新图（slideshow SS.reqToken 同纪律） */
  let PV_ON_KEY = null;

  function pvEl() { return document.getElementById("photoViewer"); }
  function pvFailMsg(fmt) {
    return (fmt === "heic" || fmt === "heif") ? T("HEIC 格式：浏览器暂不支持内联预览，可下载查看") : T("预览加载失败");
  }
  /* 有效列表态：常规路径（网格/列表图点击、JXL 回落点击）先经 lbOpen，LB_LIST/LB_INDEX 新鲜；
     直接 showDetail（未经 lbOpen）回落单项列表（计数 1/1、箭头隐藏——同旧 lbNav 隐藏态语义）。 */
  function pvListState(id) {
    const st = (HX.photos && typeof HX.photos.getLbState === "function") ? HX.photos.getLbState() : { list: [], index: -1 };
    const list = Array.isArray(st.list) ? st.list : [];
    const at = list.indexOf(id);
    if (list.length && at >= 0) return { list, index: at };
    return { list: [id], index: 0 };
  }
  function pvChrome(st) {
    const pos = document.getElementById("pvPos");
    if (pos) pos.textContent = st.list.length ? (st.index + 1) + " / " + st.list.length : "";
    const many = st.list.length >= 2;
    const prev = document.getElementById("pvPrev"), next = document.getElementById("pvNext");
    if (prev) prev.classList.toggle("hide", !many);
    if (next) next.classList.toggle("hide", !many);
  }
  /* 前后导航复用 lbGo（LB_LIST 环形 + lbUpdatePos + showDetail 重渲染语义零改动）。 */
  function pvNav(delta) {
    if (typeof lbGo === "function") lbGo(delta);
    else if (HX.photos && typeof HX.photos.lbGo === "function") HX.photos.lbGo(delta);
  }
  /* 舞台渲染：图片主角化；JXL store-only → 直接「提示+下载」；其余原图→缩略图回落，失败原位替换同提示+下载。 */
  function pvRenderDetail(d, id) {
    const stage = document.getElementById("pvStage");
    if (!stage) return;
    stage.innerHTML = "";
    const ph = (d && d.photo) || {};
    const seq = ++PV_REQ_TOKEN;
    const alive = () => PV_OPEN && PV_REQ_TOKEN === seq;
    const mkFallback = (msg) => {
      const fb = HX.photos.photoPreviewNode({ id, objectKey: ph.objectKey, format: ph.format }, msg, "modal");
      fb.style.background = "#111"; fb.style.color = "#bbb"; fb.style.borderColor = "#333";
      fb.style.width = "min(760px, 88vw)";
      return fb;
    };
    if (HX.photos.photoPreviewBlocked(ph)) {
      stage.appendChild(mkFallback(T("JXL 格式：浏览器暂不支持预览，可下载查看")));
      return;
    }
    const img = document.createElement("img");
    img.alt = ph.objectKey || "";
    const blobSrc = (url) => fetch(url, { headers: { "Authorization": "Bearer " + token } })
      .then(r => { if (!r.ok) throw new Error("HTTP " + r.status); return r.blob(); })
      .then(b => URL.createObjectURL(b));
    img.onerror = () => { if (alive() && img.parentNode) img.replaceWith(mkFallback(pvFailMsg(HX.photos.photoPreviewFormat(ph)))); };
    blobSrc("/api/vision/photo/" + id + "/original")
      .catch(() => blobSrc("/api/vision/photo/" + id + "/thumb"))
      .then(u => { if (alive()) img.src = u; })
      .catch(() => { if (alive() && img.parentNode) img.replaceWith(mkFallback(pvFailMsg(HX.photos.photoPreviewFormat(ph)))); });
    stage.appendChild(img);
  }
  /* 底部栏文件名（截断由 CSS ellipsis 承担）+ 批注面板（分类行 + 批注列表——旧模态文案键复用；批注 chip 仅在有批注时出现）。 */
  function pvRenderMeta(d, id) {
    const key = String(((d && d.photo && d.photo.objectKey) || id) || "");
    const nameEl = document.getElementById("pvName");
    if (nameEl) { nameEl.textContent = key.split("/").pop() || key; nameEl.title = key; }
    const cats = toArr(d && d.categories).map(c => (c && c.name) || String(c)).join("、") || "无";
    const annos = toArr(d && d.annotations);
    const btn = document.getElementById("pvAnnoBtn");
    if (btn) {
      btn.textContent = T("批注") + " (" + annos.length + ")";
      btn.classList.toggle("hide", annos.length === 0);
    }
    const panel = document.getElementById("pvAnnoPanel");
    if (!panel) return;
    panel.innerHTML = "";
    const catRow = document.createElement("div");
    catRow.textContent = T("文件：") + key + T("  ·  分类：") + cats;
    panel.appendChild(catRow);
    if (!annos.length) {
      const none = document.createElement("div");
      none.textContent = T("暂无批注");
      panel.appendChild(none);
    }
    annos.forEach(a => {
      const row = document.createElement("div");
      const pos = (a && a.regionX != null && a.regionY != null)
        ? " @(" + Math.round(a.regionX * 100) + "%," + Math.round(a.regionY * 100) + "%)" : "";
      row.textContent = "• " + (a && a.regionX != null ? T("[区域") + pos + "] " : T("[整图] ")) + ((a && a.body) || "");
      panel.appendChild(row);
    });
  }
  function pvResetPanel() {
    const panel = document.getElementById("pvAnnoPanel");
    if (panel) panel.classList.add("hide");
    const btn = document.getElementById("pvAnnoBtn");
    if (btn) btn.classList.add("hide");
  }
  function pvOnKey(ev) {
    if (!PV_OPEN) return;
    if (ev.key === "Escape") { ev.preventDefault(); close(); }
    else if (ev.key === "ArrowLeft") { pvNav(-1); }
    else if (ev.key === "ArrowRight") { pvNav(1); }
  }
  /* 主入口（showDetail 委托于此）：开启（首次挂键盘监听/焦点）→ 计数 chrome → 加载中占位 → 拉详情 → 渲染。 */
  async function show(id) {
    const root = pvEl();
    if (!root) return;
    if (!PV_OPEN) {
      PV_OPEN = true;
      PV_LAST_FOCUS = document.activeElement;
      root.classList.remove("hide");
      PV_ON_KEY = pvOnKey;
      document.addEventListener("keydown", PV_ON_KEY);
      const closeBtn = document.getElementById("pvClose");
      if (closeBtn && closeBtn.focus) closeBtn.focus();
    }
    pvChrome(pvListState(id));
    pvResetPanel();
    const stage = document.getElementById("pvStage");
    if (stage) {
      stage.innerHTML = "";
      const t = document.createElement("div");
      t.className = "pv-loading"; t.textContent = T("加载中…");
      stage.appendChild(t);
    }
    const { resp, body } = await api("/api/vision/photo/" + id);
    if (!PV_OPEN) return; /* 请求期间已关闭（Esc）→ 丢弃结果 */
    if (!resp.ok) {
      if (stage) {
        stage.innerHTML = "";
        const t = document.createElement("div");
        t.className = "pv-loading"; t.textContent = T("加载失败 (HTTP ") + resp.status + ")";
        stage.appendChild(t);
      }
      return;
    }
    const d = (body && body.data) || {};
    pvRenderDetail(d, id);
    pvRenderMeta(d, id);
  }
  function close() {
    if (!PV_OPEN) return;
    PV_OPEN = false;
    PV_REQ_TOKEN++; /* 在途图片请求作废 */
    const root = pvEl();
    if (root) root.classList.add("hide");
    if (PV_ON_KEY) { document.removeEventListener("keydown", PV_ON_KEY); PV_ON_KEY = null; }
    if (PV_LAST_FOCUS && PV_LAST_FOCUS.focus) PV_LAST_FOCUS.focus();
    PV_LAST_FOCUS = null;
    pvResetPanel();
  }
  /* 静态 chrome 接线（defer 脚本在 DOM 解析后执行，直接绑定安全——bindTrashView 同形态）。
     背景点击关闭：stage 为全视口 flex 层，target===stage/加载占位即命中空白区；点图片本身不关。 */
  function bindViewerChrome() {
    const closeBtn = document.getElementById("pvClose");
    if (closeBtn) closeBtn.onclick = () => close();
    const prev = document.getElementById("pvPrev");
    if (prev) prev.onclick = () => pvNav(-1);
    const next = document.getElementById("pvNext");
    if (next) next.onclick = () => pvNav(1);
    const annoBtn = document.getElementById("pvAnnoBtn");
    if (annoBtn) annoBtn.onclick = () => {
      const panel = document.getElementById("pvAnnoPanel");
      if (panel) panel.classList.toggle("hide");
    };
    const stage = document.getElementById("pvStage");
    if (stage) stage.addEventListener("click", (ev) => {
      const t = ev.target;
      if (t === stage || (t && t.classList && t.classList.contains("pv-loading"))) close();
    });
  }

  HX.photoViewer = Object.assign(HX.photoViewer || {}, {
    show, close, renderDetail: pvRenderDetail, renderMeta: pvRenderMeta,
    __live: { open: { get: () => PV_OPEN } }
  });
  bindViewerChrome();
})();
