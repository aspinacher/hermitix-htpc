/* ===== js/view-mode.js — 第278轮·界面整备批：各域列表平铺切换共享逻辑 =====
 * 用户口径①「所有的列表都应该支持切换平铺」：视频/音乐/书籍/文档四域的表格列表加 [列表|平铺] 切换；
 * 图片域已有自有网格/列表切换（domain-photos.js syncLayoutToggle + ACTIONS photo-layout）保持原样不动。
 * 共享件：持久化（localStorage hermitix_view_<domain>，默认 list=不改变现状默认）/ 切换按钮接线（直连 onclick，
 * 不走 data-act——shell.js ACTIONS 表 800/800 行冻结）/ 列表容器显隐（table-wrap ↔ 平铺网格）/ 平铺卡片与封面模板助手。
 * 各域平铺渲染器：video/books 在各自域文件（余量足）；music/docs 走新文件 js/music-tiles.js / js/docs-tiles.js
 * （domain-music.js 794/800、domain-docs.js 763/800 余量不足——新文件批先例=music-lyrics/music-history 批）。
 * IIFE + window.HX 命名空间（vm/render-harness 不支持 ESM）；全局别名由 app.js 引导层暴露。
 */
(function () {
  const HX = (globalThis.HX = globalThis.HX || {});

  /* 接入平铺切换的四域（photos 域自有切换不在此列）；容器 id 约定：<域>TableWrap ↔ <域>TileGrid */
  const DOMAINS = ["video", "music", "books", "docs"];
  const CONTAINERS = {
    video: { wrap: "videoTableWrap", grid: "videoTileGrid" },
    music: { wrap: "musicTableWrap", grid: "musicTileGrid" },
    books: { wrap: "shelfTableWrap", grid: "bookTileGrid" },
    docs: { wrap: "docsTableWrap", grid: "docsTileGrid" }
  };
  /* 切换后重拉当前列表（各域正常入口路径；视频保页码 loadVideoItems，音乐保留专辑 scope 重拉） */
  const RELOAD = {
    video: () => { const f = HX.video && HX.video.loadVideoItems; if (f) f(); },
    music: () => {
      const m = HX.music;
      if (!m || !m.loadMusic) return;
      const scope = m.musicScopeGet ? m.musicScopeGet() : null;
      if (scope && m.scopeAlbumTracks) m.scopeAlbumTracks(scope.albumId, scope.name);
      else m.loadMusic();
    },
    books: () => { const f = HX.books && HX.books.loadShelf; if (f) f(); },
    docs: () => { const f = HX.docs && HX.docs.loadDocs; if (f) f(); }
  };

  function storeKey(domain) { return "hermitix_view_" + domain; }
  function get(domain) {
    try { return localStorage.getItem(storeKey(domain)) === "flat" ? "flat" : "list"; } catch (e) { return "list"; }
  }
  function set(domain, mode) {
    try { localStorage.setItem(storeKey(domain), mode === "flat" ? "flat" : "list"); } catch (e) { /* 存储不可用忽略 */ }
  }
  function isFlat(domain) { return get(domain) === "flat"; }

  /* 列表容器显隐一步判定：域渲染入口调用（返回是否平铺）；表格包裹与平铺网格互斥显隐。 */
  function useFlat(domain) {
    const flat = isFlat(domain);
    const c = CONTAINERS[domain];
    if (c) {
      const wrap = $(c.wrap), grid = $(c.grid);
      if (wrap) wrap.classList.toggle("hide", flat);
      if (grid) grid.classList.toggle("hide", !flat);
    }
    return flat;
  }
  function sync(domain) {
    const mode = get(domain);
    document.querySelectorAll('.hx-view-toggle[data-domain="' + domain + '"] button[data-viewmode]').forEach(b =>
      b.classList.toggle("active", b.getAttribute("data-viewmode") === mode));
  }
  function apply(domain, mode) {
    set(domain, mode);
    sync(domain);
    const r = RELOAD[domain];
    if (r) r();
  }

  /* ===== 平铺卡片模板：封面块（可选）+ 标题 + 元数据行 + 紧凑操作行（内容区是主角，用户口径②） ===== */
  function tile(opts) {
    opts = opts || {};
    const card = document.createElement("div");
    card.className = "hx-tile";
    if (opts.cover) card.appendChild(opts.cover);
    const body = document.createElement("div");
    body.className = "hx-tile-body";
    const title = document.createElement("div");
    title.className = "hx-tile-title";
    title.textContent = String(opts.title == null ? "-" : opts.title);
    title.title = String(opts.title == null ? "" : opts.title);
    body.appendChild(title);
    (Array.isArray(opts.meta) ? opts.meta : []).forEach(m => {
      if (m == null || m === "") return;
      const row = document.createElement("div");
      row.className = "hx-tile-meta";
      row.textContent = String(m);
      row.title = String(m);
      body.appendChild(row);
    });
    card.appendChild(body);
    const ops = Array.isArray(opts.ops) ? opts.ops : [];
    if (ops.length) {
      const opsBox = document.createElement("div");
      opsBox.className = "hx-tile-ops";
      ops.forEach(o => { if (o) opsBox.appendChild(o); });
      card.appendChild(opsBox);
    }
    return card;
  }

  /* ===== 时长格式化（秒 → m:ss / h:mm:ss；游戏库风格批新增——视频平铺徽章口径，紧凑徽章格式与历史行「分/秒」口径不同） ===== */
  function fmtDuration(sec) {
    const s = Math.max(0, Math.floor(Number(sec) || 0));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const ss = s % 60;
    return (h ? h + ":" + String(m).padStart(2, "0") : String(m)) + ":" + String(ss).padStart(2, "0");
  }

  /* ===== 封面块：poster 给出 → 带 Authorization 的 fetch+blob img（视频 /api/media/{id}/poster 同步行内海报口径，禁预签名直链）；
   * 失败/未给出 → 占位块（标题首字，无标题用域字形 glyph——音乐/书籍/文档等无封面端点域）。
   * 游戏库风格重设计批新增可选参数（向后兼容，旧调用零影响）：kind=域标记（写 data-kind；video=播放浮层 CSS 钩子）；
   * badge=封面右下徽章文本（视频时长/书籍格式，域渲染器传数）——空值不渲染（禁假数据）。 ===== */
  function cover(opts) {
    opts = opts || {};
    const box = document.createElement("div");
    box.className = "hx-tile-cover";
    if (opts.kind) box.setAttribute("data-kind", String(opts.kind));
    const ph = document.createElement("div");
    ph.className = "hx-tile-cover-ph";
    const t = String(opts.title == null ? "" : opts.title).trim();
    ph.textContent = t ? t.charAt(0) : String(opts.glyph || "·");
    box.appendChild(ph);
    if (opts.badge != null && String(opts.badge) !== "") {
      const badge = document.createElement("span");
      badge.className = "hx-tile-badge";
      badge.textContent = String(opts.badge);
      box.appendChild(badge);
    }
    if (opts.poster) {
      fetch(opts.poster, { headers: { "Authorization": "Bearer " + token } })
        .then(r => { if (!r.ok) throw new Error("HTTP " + r.status); return r.blob(); })
        .then(b => {
          const img = document.createElement("img");
          img.alt = t;
          img.src = URL.createObjectURL(b);
          img.onerror = () => { if (img.parentNode) img.remove(); };
          box.insertBefore(img, box.firstChild);
        })
        .catch(() => { /* 取流失败留占位（禁假图） */ });
    }
    return box;
  }

  /* ===== 加载期接线：按钮直连 onclick（CSP 合规；shell.js ACTIONS 冻结不加 data-act）；active 态按持久化回填 ===== */
  DOMAINS.forEach(domain => {
    sync(domain);
    document.querySelectorAll('.hx-view-toggle[data-domain="' + domain + '"] button[data-viewmode]').forEach(btn => {
      btn.onclick = () => apply(domain, btn.getAttribute("data-viewmode") || "list");
    });
  });

  HX.viewMode = { get, set, isFlat, useFlat, sync, apply, tile, cover, fmtDuration, DOMAINS };
})();