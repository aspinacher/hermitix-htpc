/* ===== js/view-home-search.js — 首页全局搜索（COM-04 前端扇出；com-shell 收尾批） =====
 * 裁决补篇 #4 口径：不建后端聚合层——前端并发调各域 list 端点 q= 参数，本地聚合分组。
 * q 参数口径（后端实读 2026-12-16）：music /api/music/tracks（MusicEndpoints.listTracks）、books /api/books
 * （BookEndpoints.shelf）、docs /api/docs（DocsEndpoints.search，MySQL fulltext 配置时走 searchFulltext）、
 * photos /api/vision/photos（VisionEndpoints.timeline Filters.q）；响应统一 {code,data:{items}}（offset 形态）。
 * 视频域已接入（media-q 批）：/api/media 增补 q（MediaEndpoints.listMedia + MediaItemMapper.search，
 * title_raw/object_key LIKE ESCAPE '#'）；响应为 media 契约平铺 {page,size,total,items}（raw 直出无宿主信封——fetchDomainSearch 双形态兼容读取）。
 * 交互：防抖 300ms + Enter 即时；加载态/空态 EmptyState/部分失败注记；XSS 安全（条目名 textContent 渲染）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM，故不选 ES modules）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* Lucide 线性图标渲染：sprite 消费（symbol=index.html <body> 顶部 #hx-ic-<iconId>；path 数据 lucide-static@1.94.0，ISC）。iconId 缺失返回空串（优雅降级不出破图）。 */
  function hxIconSvg(iconId, size, extraStyle) {
    if (!iconId) return "";
    return '<svg class="hx-ico" width="' + size + '" height="' + size + '" aria-hidden="true"' + (extraStyle ? ' style="' + extraStyle + '"' : '') + '><use href="#hx-ic-' + iconId + '"/></svg>';
  }
  /* 扇出端点表：域 id → list 端点（域标签/图标派生自 DOMAINS 注册表，主册 §6.4 禁重复登记）。 */
  const SEARCH_ENDPOINTS = {
    photos: "/api/vision/photos",
    music: "/api/music/tracks",
    books: "/api/books",
    docs: "/api/docs",
    video: "/api/media"
  };
  /* 条目名口径（各域 list 条目的用户可控字段；textContent 渲染防 XSS）。 */
  const SEARCH_NAMES = {
    photos: (p) => {
      const when = p.takenAt ? String(p.takenAt).slice(0, 10) : "";
      const what = p.objectKey || p.id || "-";
      return when ? when + " · " + what : String(what);
    },
    music: (t) => (t.title || "(untitled)") + (t.artistName ? " · " + t.artistName : ""),
    books: (b) => (b.title || b.id || "-") + (b.author ? " · " + b.author : ""),
    docs: (d) => (d.title || d.id || "-"),
    /* media 域条目名口径对齐 domain-video.js（titleRaw || objectKey || id；textContent 渲染防 XSS）。 */
    video: (m) => (m.titleRaw || m.objectKey || m.id || "-")
  };
  const SEARCH_LIMIT = 8;
  let searchTimer = null;
  let searchSeq = 0;
  let searchWired = false;

  /* 搜索框接线（幂等——首页 refresh 每次调用，仅首次生效）。 */
  function mountGlobalSearch() {
    if (searchWired) return;
    const inp = $("globalQuery");
    if (!inp || typeof inp.addEventListener !== "function") return;
    searchWired = true;
    inp.addEventListener("input", () => {
      /* 防抖 300ms（COM-04 任务书口径）。 */
      if (searchTimer) clearTimeout(searchTimer);
      searchTimer = setTimeout(() => { searchTimer = null; runGlobalSearch(); }, 300);
    });
    inp.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        if (searchTimer) { clearTimeout(searchTimer); searchTimer = null; }
        runGlobalSearch();
      }
    });
  }

  async function fetchDomainSearch(domainId, q) {
    const out = { domainId, items: [], failed: false };
    try {
      const { resp, body } = await api(SEARCH_ENDPOINTS[domainId] + "?q=" + encodeURIComponent(q) + "&limit=" + SEARCH_LIMIT);
      /* 信封纪律：宿主信封域取 body.data.items；media 域 raw 直出平铺形态回落 body.items（domain-video.js 同款兼容读取）。 */
      const dd = (body && body.data) || body;
      const items = (resp.ok && dd && dd.items) || [];
      out.items = Array.isArray(items) ? items : [];
    } catch (e) { out.failed = true; }
    return out;
  }

  function searchGroupNode(result) {
    const d = DOM_BY_ID[result.domainId] || { id: result.domainId, label: result.domainId, iconId: "" };
    const group = document.createElement("div");
    group.className = "gs-group";
    const head = document.createElement("div");
    head.className = "gs-head";
    const badge = document.createElement("span");
    badge.className = "badge";
    badge.innerHTML = hxIconSvg(d.iconId, 14, "vertical-align:-2px") + " " + esc(T(d.label));
    head.appendChild(badge);
    const cnt = document.createElement("span");
    cnt.className = "msg";
    cnt.textContent = String(result.items.length);
    head.appendChild(cnt);
    group.appendChild(head);
    const nameFn = SEARCH_NAMES[d.id] || ((it) => String((it && (it.title || it.id)) || "-"));
    result.items.forEach(it => {
      const row = document.createElement("div");
      row.className = "gs-row";
      const name = document.createElement("span");
      name.className = "gs-name";
      let nm = "-";
      try { nm = String(nameFn(it) || "-"); } catch (e) { /* 单条异常不阻断整组 */ }
      name.textContent = nm;
      name.title = nm;
      row.appendChild(name);
      row.appendChild(mkGhostSm(T("前往"), () => { location.hash = "#" + d.id; }));
      group.appendChild(row);
    });
    return group;
  }

  /* 扇出搜索入口（首页 refresh + 输入防抖/Enter 调用）。seq 守卫防旧响应覆盖新结果。 */
  async function runGlobalSearch() {
    const box = $("globalSearchResults");
    const inp = $("globalQuery");
    if (!box || !inp) return;
    const q = String(inp.value || "").trim();
    const seq = ++searchSeq;
    if (!q) { box.innerHTML = ""; box.classList.add("hide"); return; }
    box.classList.remove("hide");
    box.innerHTML = "";
    const loading = document.createElement("div");
    loading.className = "msg";
    loading.textContent = T("正在搜索…");
    box.appendChild(loading);
    const domains = DOMAINS.filter(d => SEARCH_ENDPOINTS[d.id]);
    let results = [];
    try {
      results = await Promise.all(domains.map(d => fetchDomainSearch(d.id, q)));
    } catch (e) { results = []; }
    if (seq !== searchSeq) return; // 更新的搜索已开始——丢弃旧响应
    box.innerHTML = "";
    let total = 0, failed = 0;
    results.forEach(r => {
      if (r.failed) { failed++; return; }
      if (!r.items.length) return;
      total += r.items.length;
      box.appendChild(searchGroupNode(r));
    });
    if (!total) {
      EmptyState.show(box, (failed && failed === domains.length)
        ? { text: T("搜索失败，请稍后重试") }
        : { text: T("没有找到匹配「") + q + T("」的结果") });
    } else if (failed) {
      const note = document.createElement("div");
      note.className = "msg";
      note.textContent = T("部分域搜索失败，结果可能不完整");
      box.appendChild(note);
    }
  }

  HX.homeSearch = Object.assign(HX.homeSearch || {}, {
    mountGlobalSearch, runGlobalSearch,
  });
})();
